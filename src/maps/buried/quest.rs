//! Mined Games. Native tower choices share two physical parts. Each side
//! activates the same stage sequence, with distinct wisp routes and puzzles.
use super::super::{
    assembly::{self, Bench},
    devices::Resonated,
};
use super::*;
use crate::{
    audio::{self, SoundSource},
    damage::{EnemyDeath, ImpactSource},
    gameplay::Zombie,
    life::{LifeState, Vitality},
    rendering::AmplifierCharge,
    solo_revive::PerkInventory,
};
use avian3d::prelude::SpatialQuery;
use std::collections::VecDeque;

mod ending;
mod lantern;
mod puzzles;
mod shootout;
mod tpo;
mod wisp;

const TRAIL: &str = "maps/zombie_buried/fx_buried_ether_amp_trail";
const ORANGE: &str = "maps/zombie_buried/fx_buried_maxis_whisp_os";
const BURST: &str = "maps/zombie_buried/fx_buried_maxis_whisp_lg_os";
const BLUE: &str = "maps/zombie_buried/fx_buried_richt_whisp_center";
const SPARK: &str = "maps/zombie_buried/fx_buried_spark_gen";
const TOWER_MAXIS: &str = "maps/zombie_buried/fx_buried_tower_power_orange";
const TOWER_RICHTOFEN: &str = "maps/zombie_buried/fx_buried_tower_power_blue";
const BOLTS: &str = "maps/zombie_buried/fx_buried_tower_power_bolts";

pub(super) struct Plugin;
impl bevy::app::Plugin for Plugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Quest>()
            .init_resource::<Dialogue>()
            .init_resource::<lantern::Lantern>()
            .init_resource::<wisp::Wisp>()
            .init_resource::<tpo::Hunt>()
            .init_resource::<puzzles::Panel>()
            .init_resource::<puzzles::Maze>()
            .init_resource::<shootout::Gallery>()
            .init_resource::<ending::Ending>()
            .add_systems(
                OnEnter(GameState::StartingSession),
                (
                    setup,
                    lantern::setup,
                    wisp::setup,
                    tpo::setup,
                    puzzles::setup,
                    shootout::setup,
                    ending::setup,
                )
                    .chain()
                    .in_set(SessionSetup::Player),
            )
            .add_systems(Update, bind_tags.run_if(in_state(GameState::Playing)))
            .add_systems(
                FixedUpdate,
                (
                    tower,
                    amplifiers,
                    lantern::flight,
                    lantern::fill,
                    wisp::signs,
                    wisp::follow,
                    wisp::powered,
                    tpo::search,
                    puzzles::bells,
                    puzzles::levers,
                    shootout::start,
                    shootout::play,
                    ending::machine,
                    ending::rewards,
                    ending::possession,
                    ending::eyes,
                    dialogue,
                )
                    .chain()
                    .after(GameStep::Rewards)
                    .before(GameStep::Zombies)
                    .run_if(|session: Res<Session>| session.difficulty.quests_enabled())
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
enum Stage {
    #[default]
    Tower,
    Amplifiers,
    Lantern,
    Fuel,
    Signs,
    Wisp,
    TimeBomb,
    Puzzle,
    Sharpshooter,
    Complete,
}

#[derive(Resource, Default)]
pub(super) struct Quest {
    stage: Stage,
    side: Option<Side>,
    towers: Option<[Entity; 2]>,
    attached: usize,
    found: bool,
    lit: u32,
    broken: u32,
    overhead: Vec<Entity>,
    tubes: u32,
    histories: Vec<Stage>,
}
impl Quest {
    pub(super) fn complete(&self) -> bool {
        self.stage == Stage::Complete
    }
    fn maxis(&self) -> bool {
        self.side == Some(Side::Maxis)
    }
    fn enter(&mut self, stage: Stage) {
        self.stage = stage;
        self.histories.push(stage);
    }
    fn light(&mut self, commands: &mut Commands, game: &GameDefinition, side: Side, bolts: bool) {
        let pose = game.site("sq_end_smoke").pose;
        for e in self.overhead.drain(..) {
            native_fx::stop(commands, e);
        }
        if bolts {
            self.overhead.push(native_fx::emit(commands, BOLTS, pose));
        }
        self.overhead.push(native_fx::emit(
            commands,
            if side == Side::Maxis {
                TOWER_MAXIS
            } else {
                TOWER_RICHTOFEN
            },
            pose,
        ));
    }
}

#[derive(Resource, Default)]
struct Dialogue {
    delay: f32,
    current: Option<Entity>,
    queue: VecDeque<String>,
    intro: bool,
    town: bool,
    underground: Option<Volume>,
    met: [bool; 2],
    branches: [Vec3; 2],
}

impl Dialogue {
    fn say(&mut self, side: Side, line: &str) {
        let name = if side == Side::Maxis { "maxi" } else { "zmba" };
        self.queue.push_back(format!("vox_{name}_sidequest_{line}"));
    }
    fn stage(&mut self, side: Side, lines: &[&str]) {
        self.queue.clear();
        for line in lines {
            self.say(side, line);
        }
    }
}

fn dialogue(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    quest: Res<Quest>,
    profile: Res<Profile>,
    mut dialogue: ResMut<Dialogue>,
    players: Query<(Entity, &Transform, &Collider), With<Player>>,
    live: Query<(), With<SessionEntity>>,
) {
    let Ok((player, pose, body)) = players.single() else {
        return;
    };
    if !dialogue.intro {
        dialogue.delay = 5.;
        dialogue.intro = true;
        for line in 1..=5 {
            dialogue.say(Side::Maxis, &format!("maxis_start_{line}_0"));
        }
    }
    if quest.stage == Stage::Tower
        && !dialogue.town
        && dialogue
            .underground
            .as_ref()
            .is_some_and(|v| v.touches(pose, body))
    {
        dialogue.town = true;
        dialogue.say(Side::Maxis, "town_0");
        dialogue.say(Side::Maxis, "town_1");
        if profile.tower(MapId::Buried) != Some(Side::Richtofen) {
            for line in 1..=3 {
                dialogue.say(Side::Richtofen, &format!("zmba_start_{}_0", 2 * line - 1));
                dialogue
                    .queue
                    .push_back(format!("vox_plr_1_respond_richtofen_{}", line - 1));
            }
        }
    }
    if quest.stage == Stage::Tower {
        for (i, side) in [Side::Maxis, Side::Richtofen].into_iter().enumerate() {
            if !dialogue.met[i]
                && pose.translation.distance_squared(dialogue.branches[i]) < (128. * INCH).powi(2)
            {
                dialogue.met[i] = true;
                dialogue.stage(side, &["gallows_0", "gallows_1"]);
            }
        }
    }
    dialogue.delay -= time.delta_secs();
    if dialogue.delay > 0. || dialogue.current.is_some_and(|e| live.contains(e)) {
        return;
    }
    while let Some(line) = dialogue.queue.pop_front() {
        if let Some(alias) = audio::resolve_alias(&game, &line) {
            dialogue.current = Some(audio::emit(
                &mut commands,
                alias,
                SoundSource::attached(player),
            ));
            break;
        }
    }
}

#[derive(Component)]
struct Anchor {
    root: Entity,
    joint: &'static str,
}

fn anchor(commands: &mut Commands, root: Entity, joint: &'static str, entity: Entity) {
    commands
        .entity(entity)
        .insert((Anchor { root, joint }, Visibility::Hidden));
}

fn bind_tags(
    mut commands: Commands,
    anchors: Query<(Entity, &Anchor)>,
    children: Query<&Children>,
    joints: Query<(&Name, &GlobalTransform)>,
) {
    for (e, anchor) in &anchors {
        let Some(pose) = children.iter_descendants(anchor.root).find_map(|id| {
            let (name, pose) = joints.get(id).ok()?;
            (name.as_str() == anchor.joint && pose.translation() != Vec3::ZERO).then_some(pose)
        }) else {
            continue;
        };
        commands.entity(e).remove::<Anchor>().insert((
            pose.compute_transform().with_scale(Vec3::ONE),
            Visibility::Inherited,
        ));
    }
}

#[derive(Component)]
struct Crystal {
    spot: u32,
    sound: Option<Entity>,
    hits: u8,
    broken: bool,
    resonator: Option<Entity>,
    pulse: f32,
}

fn setup(
    mut commands: Commands,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    mut state: ResMut<Quest>,
    mut voices: ResMut<Dialogue>,
    profile: Res<Profile>,
    session: Res<Session>,
    pieces: Query<(Entity, &Part)>,
    benches: Query<(Entity, &Bench)>,
) {
    let towers = ["sq_gallows", "sq_guillotine"].map(|n| game.site(n));
    *state = Quest {
        towers: Some(towers.map(|s| s.spawn(&mut commands, &game, &server))),
        histories: vec![Stage::Tower],
        ..default()
    };
    *voices = Dialogue {
        branches: towers.map(|s| s.pose.translation),
        underground: Some(Volume::new(game.site("sq_player_underground"))),
        ..default()
    };
    if !session.difficulty.quests_enabled() {
        for (entity, item) in &pieces {
            if matches!(item.recipe, Recipe::Maxis | Recipe::Richtofen) {
                commands.entity(entity).despawn();
            }
        }
        for (entity, bench) in &benches {
            if matches!(bench.recipe, Recipe::Maxis | Recipe::Richtofen) {
                commands.entity(entity).despawn();
            }
        }
        return;
    }
    if let Some(side) = profile.tower(MapId::Buried) {
        state.light(&mut commands, &game, side, true);
        let built = if side == Side::Maxis {
            Recipe::Maxis
        } else {
            Recipe::Richtofen
        };
        for (e, part) in &pieces {
            if part.recipe == built
                && !matches!(
                    part.model.as_str(),
                    "p6_zm_bu_sq_wire_spool" | "p6_zm_bu_sq_antenna"
                )
            {
                commands.entity(e).despawn();
            }
        }
        for (e, bench) in &benches {
            if bench.recipe == built {
                commands.entity(e).despawn();
            }
        }
    }
    for spot in sites(&game, "sq_amplifier_spot") {
        let e = spot.spawn(&mut commands, &game, &server);
        let drone = audio::emit_loop(
            &mut commands,
            "zmb_sq_amplifier_empty_loop",
            SoundSource::attached(e),
        );
        commands.entity(e).insert((
            paralyzer::Amplifier,
            AmplifierCharge(0.),
            Crystal {
                spot: spot.id,
                sound: Some(drone),
                hits: 0,
                broken: false,
                resonator: None,
                pulse: 0.,
            },
        ));
    }
}

fn tower(
    mut commands: Commands,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    assembly: Res<Assembly>,
    mut state: ResMut<Quest>,
    mut voices: ResMut<Dialogue>,
    pieces: Query<(Entity, &Part)>,
    benches: Query<(Entity, &Bench)>,
) {
    if state.stage != Stage::Tower || state.attached == assembly.attached.len() {
        return;
    }
    for item in &assembly.attached[state.attached..] {
        let (side, index) = match item.recipe {
            Recipe::Maxis => (Side::Maxis, 0),
            Recipe::Richtofen => (Side::Richtofen, 1),
            _ => continue,
        };
        let tags: &[&str] = match item.model.as_str() {
            "p6_zm_bu_sq_vaccume_tube" => &["j_vaccume_01", "j_vaccume_02"],
            "p6_zm_bu_sq_buildable_battery" => &["j_battery"],
            "p6_zm_bu_sq_crystal" => &["j_crystal_01"],
            "p6_zm_bu_sq_satellite_dish" => &["j_satellite"],
            "p6_zm_bu_sq_antenna" => &["j_antenna"],
            "p6_zm_bu_sq_wire_spool" => {
                if index == 0 {
                    &["j_wire"]
                } else {
                    &["j_spool"]
                }
            }
            _ => continue,
        };
        for &tag in tags {
            let part = prop(
                &mut commands,
                &game,
                &server,
                &item.model,
                Transform::IDENTITY,
            );
            anchor(&mut commands, state.towers.unwrap()[index], tag, part);
        }
        // With one shared part installed the other branch cannot be built
        // this game. Leave both unique parts available until that point.
        if state.side.is_none()
            && matches!(
                item.model.as_str(),
                "p6_zm_bu_sq_wire_spool" | "p6_zm_bu_sq_antenna"
            )
        {
            state.side = Some(side);
            let other = if index == 0 {
                Recipe::Richtofen
            } else {
                Recipe::Maxis
            };
            for (e, bench) in &benches {
                if bench.recipe == other {
                    commands.entity(e).despawn();
                }
            }
            for (e, p) in &pieces {
                if p.recipe == other
                    && !matches!(
                        p.model.as_str(),
                        "p6_zm_bu_sq_wire_spool" | "p6_zm_bu_sq_antenna"
                    )
                {
                    commands.entity(e).despawn();
                }
            }
        }
    }
    state.attached = assembly.attached.len();
    if assembly.built(Recipe::Maxis) || assembly.built(Recipe::Richtofen) {
        state.side = Some(if assembly.built(Recipe::Maxis) {
            Side::Maxis
        } else {
            Side::Richtofen
        });
        state.enter(Stage::Amplifiers);
        voices.queue.clear();
    }
}

fn amplifiers(
    mut commands: Commands,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    time: Res<Time<Fixed>>,
    mut state: ResMut<Quest>,
    mut voices: ResMut<Dialogue>,
    players: Query<&Transform, With<Player>>,
    mut hits: MessageReader<paralyzer::Amplified>,
    mut blasts: MessageReader<Resonated>,
    mut crystals: Query<(Entity, &Transform, &mut Crystal, &mut AmplifierCharge)>,
) {
    let in_progress = matches!(state.stage, Stage::Tower | Stage::Amplifiers);
    for hit in hits.read() {
        let Ok((e, pose, mut crystal, mut shader)) = crystals.get_mut(hit.0) else {
            continue;
        };
        if !in_progress || crystal.broken || crystal.hits >= 25 {
            continue;
        }
        crystal.hits += 1;
        shader.0 = crystal.hits as f32 / 25.;
        if crystal.hits == 25 {
            state.lit += 1;
            if let Some(s) = crystal.sound.take() {
                audio::fade_out(&mut commands, s, 0.1);
            }
            crystal.sound = Some(audio::emit_loop(
                &mut commands,
                "zmb_sq_amplifier_full_loop",
                SoundSource::attached(e),
            ));
            sound(&mut commands, "zmb_sq_amplifier_fill", pose.translation);
            if state.lit == 1 && state.side == Some(Side::Richtofen) {
                voices.stage(Side::Richtofen, &["amp_2", "amp_3"]);
            }
        }
    }
    for blast in blasts.read() {
        if !in_progress {
            continue;
        }
        let Some((e, pose, mut crystal, mut shader)) = crystals
            .iter_mut()
            .find(|(_, _, c, _)| c.spot == blast.target)
        else {
            continue;
        };
        if crystal.broken {
            continue;
        }
        if crystal.hits == 25 {
            state.lit -= 1;
        }
        crystal.broken = true;
        crystal.resonator = Some(blast.device);
        state.broken += 1;
        shader.0 = 0.;
        if let Some(s) = crystal.sound.take() {
            audio::fade_out(&mut commands, s, 0.1);
        }
        let model = native_scene(&game, "p6_zm_bu_ether_amplifier_dmg").expect("broken amplifier");
        commands
            .entity(e)
            .remove::<paralyzer::Amplifier>()
            .insert(WorldAssetRoot(server.load(model.clone())));
        sound(&mut commands, "zmb_sq_amplifier_destroy", pose.translation);
        native_fx::emit(&mut commands, SPARK, *pose);
        if state.maxis() {
            voices.say(Side::Maxis, &format!("amp_{}", 1 + state.broken));
        }
    }
    for (_, pose, mut crystal, _) in &mut crystals {
        if crystal.broken {
            continue;
        }
        if !state.found
            && state.stage == Stage::Amplifiers
            && players.single().is_ok_and(|p| {
                p.translation.distance_squared(pose.translation) < (128. * INCH).powi(2)
            })
        {
            voices.stage(state.side.unwrap(), &["amp_0", "amp_1"]);
            state.found = true;
        }
        if crystal.hits == 25 {
            crystal.pulse -= time.delta_secs();
            if crystal.pulse <= 0. {
                crystal.pulse += 1.;
                native_fx::emit(
                    &mut commands,
                    TRAIL,
                    Transform::from_translation(pose.translation + Vec3::Y * 46. * INCH),
                );
            }
        }
    }
    if state.stage == Stage::Amplifiers && (state.broken == 4 || state.lit == 4) {
        state.enter(Stage::Lantern);
        if state.maxis() {
            voices.say(Side::Maxis, "gl_0");
            voices.say(Side::Maxis, "gl_1");
        } else {
            voices.say(Side::Richtofen, "gl_0");
        }
    }
}

fn receive(
    commands: &mut Commands,
    game: &GameDefinition,
    server: &AssetServer,
    assembly: &mut Assembly,
    recipe: Recipe,
    at: Vec3,
) {
    let item = game
        .map
        .parts()
        .into_iter()
        .find(|p| p.recipe == recipe)
        .expect("quest pickup");
    let slot = item.slot;
    if let Some(previous) = assembly.held[slot].replace(item) {
        assembly::spawn_part(
            commands,
            server,
            game,
            previous,
            Transform::from_translation(at),
        );
    }
    sound(commands, "zmb_buildable_pickup", at);
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &mut World, result: &mut serde_json::Value) {
    let Some(state) = world.get_resource::<Quest>() else {
        return;
    };
    result["quest"] = serde_json::json!({
        "stage":state.stage,"side":state.side,"broken":state.broken,"lit":state.lit,"tubes":state.tubes,"history":state.histories
    });
    let q = &mut result["quest"];
    q["amplifiers"]=serde_json::json!(world.query::<(&Crystal,&Transform)>().iter(world).map(|(c,t)|serde_json::json!({"id":c.spot,"position":t.translation,"hits":c.hits,"broken":c.broken,"resonator":c.resonator.map(|e|e.to_bits())})).collect::<Vec<_>>());
    lantern::inspect(world, q);
    wisp::inspect(world, q);
    tpo::inspect(world, q);
    puzzles::inspect(world, q);
    shootout::inspect(world, q);
    ending::inspect(world, q);
}
