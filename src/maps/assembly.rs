use super::*;
use crate::{gameplay::Session, player::Player, weapons::WeaponInventory};
use std::collections::{BTreeMap, BTreeSet};

macro_rules! recipes {
    ($($kind:ident => ($key:literal, $title:literal)),* $(,)?) => {
        #[derive(Debug,Clone,Copy,PartialEq,Eq,PartialOrd,Ord,serde::Serialize,serde::Deserialize)]
        pub(crate) enum Recipe {
            $(#[serde(rename=$key)] $kind),*
        }
        impl Recipe {
            pub fn key(self)->&'static str {match self {$(Self::$kind=>$key),*}}
            pub fn title(self)->&'static str {match self {$(Self::$kind=>$title),*}}
        }
    }
}

recipes! {
    Trample=>("springpad_zm","Trample Steam"),
    Sliquifier=>("slipgun_zm","Sliquifier"),
    Keys=>("keys_zm","Key"),
    Table=>("sq_common","Navcard Table"),
    Pack=>("pap","Pack-a-Punch"),
    Shield=>("riotshield_zm","Zombie Shield"),
    Switch=>("powerswitch","Power Switch"),
    Turbine=>("turbine","Turbine"),
    Turret=>("turret","Turret"),
    Trap=>("electric_trap","Electric Trap"),
    JetGun=>("jetgun_zm","Jet Gun"),
    Plow=>("cattlecatcher","Bus Plow"),
    Hatch=>("bushatch","Roof Hatch"),
    Ladder=>("busladder","Bus Ladder"),
    Lantern=>("buried_sq_oillamp","Lantern"),
    Tpo=>("buried_sq_tpo_switch","Switch"),
    Maxis=>("buried_sq_bt_m_tower","Signal Amplifier"),
    Richtofen=>("buried_sq_bt_r_tower","Satellite Array"),
    Resonator=>("subwoofer_zm","Subsurface Resonator"),
    Chopper=>("headchopper_zm","Head Chopper"),
    Booze=>("booze","Booze"),
    Candy=>("candy","Candy"),
    Chalk=>("chalk","Chalk"),
}
impl Recipe {
    fn bench(self) -> Option<&'static str> {
        match self {
            Self::Chopper => Some("headchopper"),
            Self::Maxis => Some("sq_m_tower"),
            Self::Richtofen => Some("sq_r_tower"),
            Self::Keys
            | Self::Plow
            | Self::Ladder
            | Self::Hatch
            | Self::Lantern
            | Self::Tpo
            | Self::Candy
            | Self::Chalk
            | Self::Booze => None,
            _ => Some(self.key()),
        }
    }
    pub fn deployable(self) -> bool {
        matches!(
            self,
            Self::Trample
                | Self::Turbine
                | Self::Shield
                | Self::Turret
                | Self::Trap
                | Self::Chopper
                | Self::Resonator
        )
    }
    fn weapon(self) -> Option<&'static str> {
        match self {
            Self::JetGun => Some("weapon.jetgun_zm"),
            Self::Sliquifier => Some("weapon.slipgun_zm"),
            _ => None,
        }
    }
}

#[derive(Component, Clone, serde::Deserialize, serde::Serialize)]
pub(crate) struct Part {
    pub recipe: Recipe,
    pub model: String,
    pub icon: String,
    radius: f32,
    height: f32,
    drop: f32,
    pub(super) slot: usize,
    #[serde(default)]
    pub source: u32,
}

impl Part {
    pub(super) fn spawn_pose(&self, game: &GameDefinition) -> Option<Transform> {
        game.sites
            .iter()
            .find(|s| s.id == self.source)
            .map(|s| s.pose)
    }

    fn fits(&self, recipe: Recipe) -> bool {
        self.recipe == recipe
            || (recipe == Recipe::Richtofen
                && matches!(
                    self.model.as_str(),
                    "p6_zm_bu_sq_antenna" | "p6_zm_bu_sq_wire_spool"
                ))
    }

    fn title(&self) -> &str {
        match self.model.as_str() {
            "t6_wpn_lmg_rpd_world" => "RPD",
            "p6_zm_buildable_pap_body" => "machine body",
            "p6_zm_buildable_pswitch_body" => "control panel",
            "p6_zm_buildable_etrap_base" => "coil",
            "p6_zm_buildable_etrap_tvtube" => "vacuum tube",
            "p6_zm_buildable_jetgun_guages" => "pressure gauges",
            "p6_zm_buildable_pswitch_hand" => "severed hand",
            "p6_zm_buildable_tramplesteam_flag" => "flag",
            "p6_zm_bu_sq_vaccume_tube" => "vacuum tube",
            "p6_zm_bu_sq_wire_spool" => "wire spool",
            "p6_zm_buildable_sq_electric_box" => "power box",
            "p6_zm_bu_sq_satellite_dish" => "satellite dish",
            _ if self.recipe.bench().is_none() => self.recipe.title(),
            _ => self.model.rsplit('_').next().unwrap(),
        }
    }
}

#[derive(Resource, Default, serde::Serialize)]
pub(crate) struct Assembly {
    pub held: [Option<Part>; 3],
    pub equipment: Option<Recipe>,
    pub attached: Vec<Part>,
    pub completed: BTreeSet<Recipe>,
    pub taken: BTreeSet<Recipe>,
    pub durability: f32,
    #[serde(skip)]
    pub(super) required: BTreeMap<Recipe, usize>,
    #[serde(skip)]
    sound: Option<Entity>,
    #[serde(skip)]
    dust: f32,
}
impl Assembly {
    pub fn built(&self, recipe: Recipe) -> bool {
        self.completed.contains(&recipe)
    }
    pub fn installed(&self, model: &str) -> bool {
        self.attached.iter().any(|item| item.model == model)
    }
    pub fn carrying(&self, recipe: Recipe) -> bool {
        self.held.iter().flatten().any(|item| item.fits(recipe))
    }
    pub fn take(&mut self, recipe: Recipe) -> Option<Part> {
        self.held
            .iter_mut()
            .find(|p| p.as_ref().is_some_and(|p| p.fits(recipe)))?
            .take()
    }
    pub fn attach(&mut self, recipe: Recipe) -> bool {
        let Some(mut item) = self.take(recipe) else {
            return false;
        };
        item.recipe = recipe;
        self.attached.push(item);
        if self.attached.iter().filter(|p| p.recipe == recipe).count() == self.required[&recipe] {
            self.completed.insert(recipe);
        }
        true
    }
}

#[derive(Component)]
pub(super) struct Bench {
    pub recipe: Recipe,
    pub(super) result: Option<Entity>,
}

pub(super) struct Plugin;
impl bevy::app::Plugin for Plugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Assembly>()
            .add_systems(
                OnEnter(GameState::StartingSession),
                (
                    crate::session::reset::<Assembly>.in_set(SessionSetup::Prepare),
                    setup.in_set(SessionSetup::World),
                ),
            )
            .add_systems(
                FixedUpdate,
                (
                    refresh
                        .after(GameStep::Movement)
                        .before(crate::interactions::SelectInteraction)
                        .run_if(in_state(GameState::Playing)),
                    (pickup, assemble, building_effects).chain().in_set(UseMap),
                ),
            );
    }
}

impl MapId {
    pub(crate) fn parts(self) -> Vec<Part> {
        let source = match self {
            Self::DieRise => include_str!("../../gameplay/dierise/parts.json"),
            Self::TranZit => include_str!("../../gameplay/tranzit/parts.json"),
            Self::Buried => include_str!("../../gameplay/buried/parts.json"),
            Self::Origins => return Vec::new(),
        };
        serde_json::from_str(source).expect("valid part definitions")
    }
}

fn setup(
    mut commands: Commands,
    server: Res<AssetServer>,
    game: Res<GameDefinition>,
    mut session: ResMut<Session>,
    mut assembly: ResMut<Assembly>,
) {
    let mut bus_locations = Vec::<Vec3>::new();
    for part in game.map.parts() {
        let recipe = part.recipe;
        if recipe == Recipe::Table && !session.difficulty.quests_enabled() {
            continue;
        }
        *assembly.required.entry(recipe).or_default() += 1;
        if recipe != Recipe::Richtofen && part.fits(Recipe::Richtofen) {
            *assembly.required.entry(Recipe::Richtofen).or_default() += 1;
        }
        let target = format!("{}_{}", recipe.key(), part.model);
        let upgrade = matches!(recipe, Recipe::Hatch | Recipe::Ladder | Recipe::Plow);
        let mut candidates: Vec<_> = game
            .sites
            .iter()
            .filter(|s| s.class() == "script_struct" && s.named(&target))
            .filter(|s| {
                !upgrade
                    || bus_locations
                        .iter()
                        .all(|p| p.distance(s.pose.translation) > 6.)
            })
            .collect();
        let count = match (game.map, recipe) {
            (MapId::DieRise, Recipe::Keys) => 4,
            (_, Recipe::Chalk) => candidates.len(),
            (_, Recipe::Lantern | Recipe::Tpo) => 0,
            _ => 1,
        };
        for _ in 0..count {
            if candidates.is_empty() {
                break;
            }
            let pick = candidates
                .iter()
                .position(|p| p.get("script_forcespawn") == "1")
                .unwrap_or_else(|| session.random() as usize % candidates.len());
            let site = candidates.swap_remove(pick);
            if upgrade {
                bus_locations.push(site.pose.translation);
            }
            let mut piece = part.clone();
            piece.source = site.id;
            piece.model = site.model().to_owned();
            spawn_part(&mut commands, &server, &game, piece, site.pose);
        }
    }
    for recipe in assembly.required.keys().copied() {
        let Some(key) = recipe.bench() else {
            continue;
        };
        let placement = game.site(&format!("{key}_buildable_trigger"));
        let result = game
            .sites
            .iter()
            .find(|s| s.class() == "script_model" && s.named(placement.get("target")))
            .filter(|_| !matches!(recipe, Recipe::Pack | Recipe::Switch))
            .map(|s| {
                let model = if recipe == Recipe::Chopper {
                    "t6_wpn_zmb_chopper"
                } else {
                    s.model()
                };
                let entity = prop(&mut commands, &game, &server, model, s.pose);
                commands.entity(entity).insert(Visibility::Hidden);
                entity
            });
        commands.spawn((
            SessionEntity,
            placement.pose,
            Bench { recipe, result },
            UseSite::new("").disabled(),
        ));
    }
    for s in game
        .sites
        .iter()
        .filter(|s| s.model() == "p6_zm_work_bench" && s.class() == "script_model")
    {
        s.spawn(&mut commands, &game, &server);
    }
}

pub(super) fn spawn_part(
    commands: &mut Commands,
    server: &AssetServer,
    game: &GameDefinition,
    item: Part,
    pose: Transform,
) -> Entity {
    let e = prop(commands, game, server, &item.model, pose);
    let mut site = UseSite::new(format!("pick up {}", item.title()));
    site.reach = (item.radius + 40.) * INCH;
    site.offset = Vec3::Y * item.height.min(20.) * 0.35 * INCH;
    commands.entity(e).insert((site, item));
    e
}

pub(super) fn return_to_spawn(
    commands: &mut Commands,
    server: &AssetServer,
    game: &GameDefinition,
    item: Part,
    fallback: Transform,
) -> Entity {
    let original = item.spawn_pose(game).unwrap_or(fallback);
    spawn_part(commands, server, game, item, original)
}

fn pickup(
    mut commands: Commands,
    mut events: MessageReader<Activated>,
    pieces: Query<(&Part, &Transform)>,
    lava: Query<&Lava>,
    on_bus: Res<OnBus>,
    mut assembly: ResMut<Assembly>,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    players: Query<(&Player, &Transform)>,
) {
    for &Activated(e) in events.read() {
        let Ok((part, pose)) = pieces.get(e) else {
            continue;
        };
        if let Some(previous) = assembly.held[part.slot].replace(part.clone()) {
            let mut drop = *pose;
            if let Ok((player, transform)) = players.single() {
                drop.translation =
                    transform.translation + Vec3::Y * (previous.drop * INCH - player.height * 0.5);
                drop.rotation = Quat::from_rotation_y(player.yaw);
            }
            if lava
                .single()
                .is_ok_and(|lava| !lava.safe_drop(&previous.model, drop.translation, on_bus.0))
            {
                return_to_spawn(&mut commands, &server, &game, previous, *pose);
            } else {
                spawn_part(&mut commands, &server, &game, previous, drop);
            }
        }
        sound(&mut commands, "zmb_buildable_pickup", pose.translation);
        commands.entity(e).despawn();
    }
}

fn refresh(assembly: Res<Assembly>, mut benches: Query<(&Bench, &mut UseSite)>) {
    if !assembly.is_changed() {
        return;
    }
    for (bench, mut site) in &mut benches {
        let recipe = bench.recipe;
        if assembly.built(recipe) {
            if (recipe.deployable() && assembly.equipment != Some(recipe))
                || (recipe.weapon().is_some() && !assembly.taken.contains(&recipe))
            {
                site.prompt(format!("take {}", recipe.title()), 0.);
            } else {
                site.enabled = false;
            }
        } else if assembly.carrying(recipe) {
            site.prompt(format!("add part to {}", recipe.title()), motion::wait(3.));
        } else {
            let count = assembly
                .attached
                .iter()
                .filter(|part| part.recipe == recipe)
                .count();
            site.hint(format!(
                "{} â€¢ Parts {count}/{}",
                recipe.title(),
                assembly.required[&recipe]
            ));
        }
    }
}

fn assemble(
    mut commands: Commands,
    game: Res<GameDefinition>,
    mut events: MessageReader<Activated>,
    mut assembly: ResMut<Assembly>,
    benches: Query<(&Bench, &Transform)>,
    mut players: Query<&mut WeaponInventory, With<Player>>,
) {
    for &Activated(e) in events.read() {
        let Ok((bench, pose)) = benches.get(e) else {
            continue;
        };
        let recipe = bench.recipe;
        if assembly.built(recipe) {
            if let Some(id) = recipe.weapon() {
                if let Some(weapon) = game.content.weapons.iter().find(|w| w.id.0 == id)
                    && let Ok(mut inventory) = players.single_mut()
                    && inventory.receive(weapon).is_ok()
                {
                    assembly.taken.insert(recipe);
                    if let Some(result) = bench.result {
                        commands.entity(result).insert(Visibility::Hidden);
                    }
                }
            } else if recipe.deployable() {
                assembly.equipment = Some(recipe);
                assembly.durability = 1.;
            }
            sound(&mut commands, "zmb_buildable_pickup", pose.translation);
        } else if assembly.attach(recipe) {
            if assembly.built(recipe) {
                if let Some(result) = bench.result {
                    commands.entity(result).insert(Visibility::Inherited);
                }
                sound(&mut commands, "zmb_buildable_complete", pose.translation);
            } else {
                sound(&mut commands, "zmb_buildable_piece_add", pose.translation);
            }
        }
    }
}

fn building_effects(
    mut commands: Commands,
    focus: Res<crate::interactions::InteractionFocus>,
    benches: Query<&Transform, With<Bench>>,
    mut assembly: ResMut<Assembly>,
    time: Res<Time<Fixed>>,
) {
    if focus.progress > 0.
        && let Some(t) = focus.target.and_then(|e| benches.get(e).ok())
    {
        if assembly.sound.is_none() {
            assembly.sound = Some(crate::audio::emit_loop(
                &mut commands,
                "zmb_buildable_loop",
                crate::audio::SoundSource::World(t.translation),
            ));
        }
        assembly.dust -= time.delta_secs();
        if assembly.dust <= 0. {
            crate::native_fx::emit(
                &mut commands,
                "maps/zombie/fx_zmb_buildable_assemble_dust",
                *t,
            );
            assembly.dust += 0.5;
        }
    } else if assembly.sound.is_some() {
        let entity = assembly.sound.take().unwrap();
        crate::audio::fade_out(&mut commands, entity, 0.1);
        assembly.dust = 0.;
    }
}
