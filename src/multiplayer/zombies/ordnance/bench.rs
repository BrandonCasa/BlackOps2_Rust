//! A shared four-part workbench. Placements come from the same script sites
//! as the single-player recipe. Only the host handles pickup or construction.
use super::*;
use crate::{
    assets::native_scene,
    maps::{MapId, Recipe, Site},
};
use bevy::world_serialization::WorldAssetRoot;

const COUNT: usize = 4;
const BUILD: f32 = 3.;

struct Prop {
    pose: Transform,
    model: String,
}

impl Prop {
    fn at(site: &Site) -> Option<Self> {
        Some(Self {
            pose: site.pose,
            model: site.fields.get("model")?.clone(),
        })
    }
}

#[derive(Resource)]
pub(in crate::multiplayer::zombies) struct Layout {
    bench: Vec3,
    parts: [Prop; COUNT],
    result: Option<Prop>,
    table: Option<Prop>,
}

impl Layout {
    pub(super) fn load(game: &GameDefinition) -> Option<Self> {
        if game.map != MapId::DieRise {
            return None;
        }
        game.content.weapon_named("weapon.slipgun_zm")?;
        let matches = |s: &Site, k: &str, v: &str| s.fields.get(k).is_some_and(|field| field == v);
        let trigger = game
            .sites
            .iter()
            .find(|s| matches(s, "targetname", "slipgun_zm_buildable_trigger"))?;
        let bench = trigger.pose.translation;
        let result = trigger
            .fields
            .get("target")
            .and_then(|target| {
                game.sites.iter().find(|s| {
                    matches(s, "targetname", target) && matches(s, "classname", "script_model")
                })
            })
            .and_then(Prop::at);
        let table = game
            .sites
            .iter()
            .filter(|s| {
                matches(s, "model", "p6_zm_work_bench") && matches(s, "classname", "script_model")
            })
            .min_by(|a, b| {
                a.pose
                    .translation
                    .distance_squared(bench)
                    .total_cmp(&b.pose.translation.distance_squared(bench))
            })
            .filter(|s| s.pose.translation.distance_squared(bench) < 9.)
            .and_then(Prop::at);
        // Choose the same authored slot on every peer, even for a late join.
        let mut parts = Vec::new();
        for part in game
            .map
            .parts()
            .into_iter()
            .filter(|p| p.recipe == Recipe::Sliquifier)
        {
            let target = format!("{}_{}", part.recipe.key(), part.model);
            let site = game
                .sites
                .iter()
                .filter(|s| {
                    matches(s, "targetname", &target) && matches(s, "classname", "script_struct")
                })
                .min_by_key(|s| (!matches(s, "script_forcespawn", "1"), s.id))?;
            parts.push(Prop::at(site)?);
        }
        Some(Self {
            bench,
            parts: parts.try_into().ok()?,
            result,
            table,
        })
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
enum Stage {
    #[default]
    Loose,
    Carried(u8),
    Installed,
}
#[derive(Clone, Default, Serialize, Deserialize)]
pub(in crate::multiplayer::zombies) struct Workbench {
    parts: [Stage; COUNT],
    progress: [f32; MAX_ZOMBIES_PLAYERS as usize],
    claimed: Option<u8>,
}

impl Workbench {
    fn built(&self) -> bool {
        self.parts.iter().all(|s| *s == Stage::Installed)
    }
    pub(in crate::multiplayer::zombies) fn valid(&self) -> bool {
        self.claimed
            .is_none_or(|id| id < MAX_ZOMBIES_PLAYERS && self.built())
            && self.progress.iter().all(|p| (0. ..BUILD).contains(p))
            && self.parts.iter().enumerate().all(|(index, s)| match s {
                Stage::Carried(id) => *id < MAX_ZOMBIES_PLAYERS && !self.parts[..index].contains(s),
                _ => true,
            })
    }
    pub(in crate::multiplayer::zombies) fn release(&mut self, id: u8) {
        self.cancel(id);
        if self.claimed == Some(id) {
            self.claimed = None;
        }
        for piece in &mut self.parts {
            if *piece == Stage::Carried(id) {
                *piece = Stage::Loose;
            }
        }
    }
    pub(in crate::multiplayer::zombies) fn cancel(&mut self, id: u8) {
        self.progress[id as usize] = 0.;
    }

    pub(in crate::multiplayer::zombies) fn interact(
        &mut self,
        game: &GameDefinition,
        layout: &Layout,
        player: &mut Survivor,
        feet: Vec3,
        held: bool,
        dt: f32,
    ) -> bool {
        let id = player.id;
        let pressed = held && !player.previous.interact;
        let distance = |point: Vec3| {
            point.distance(feet.with_y(point.y.clamp(feet.y, feet.y + player.player.height)))
        };
        let at_bench = distance(layout.bench) <= game.tuning.use_radius;
        let carrying = self.parts.iter().position(|s| *s == Stage::Carried(id));
        if at_bench && let Some(index) = carrying {
            let progress = &mut self.progress[id as usize];
            *progress = if held { *progress + dt } else { 0. };
            player.prompt = format!(
                "Hold to add Sliquifier part  [{:.0}%]",
                (*progress / BUILD * 100.).min(100.)
            );
            if *progress + 1e-5 >= BUILD {
                self.parts[index] = Stage::Installed;
                *progress = 0.;
            }
            return true;
        }
        self.cancel(id);
        if at_bench && self.built() && self.claimed.is_none() {
            player.prompt.push_str("Take Sliquifier");
            if pressed
                && let Some(gun) = game.content.weapon_named("weapon.slipgun_zm")
                && player.inventory.receive(gun).is_ok()
            {
                self.claimed = Some(id);
            }
            return true;
        }
        if carrying.is_none()
            && let Some((index, _)) = layout
                .parts
                .iter()
                .enumerate()
                .filter(|(i, _)| self.parts[*i] == Stage::Loose)
                .map(|(i, p)| (i, distance(p.pose.translation)))
                .filter(|(_, d)| *d <= game.tuning.use_radius)
                .min_by(|a, b| a.1.total_cmp(&b.1))
        {
            player.prompt.push_str("Pick up Sliquifier part");
            if pressed {
                self.parts[index] = Stage::Carried(id);
            }
            return true;
        }
        if at_bench && !self.built() {
            let installed = self
                .parts
                .iter()
                .filter(|&&s| s == Stage::Installed)
                .count();
            player.prompt = format!("Sliquifier  [{installed}/{COUNT}]");
            return true;
        }
        false
    }

    #[cfg(feature = "dev-tools")]
    pub(super) fn inspect(&self, layout: Option<&Layout>) -> serde_json::Value {
        use serde_json::json;
        let Some(layout) = layout else {
            return serde_json::Value::Null;
        };
        let parts = layout
            .parts
            .iter()
            .zip(self.parts)
            .map(|(p, stage)| {
                json!({
                    "model":p.model, "origin":p.pose.translation.to_array(),
                    "taken":stage!=Stage::Loose,"installed":stage==Stage::Installed,
                    "carried_by": if let Stage::Carried(id)=stage {Some(id)} else {None},
                })
            })
            .collect::<Vec<_>>();
        json!({"bench":layout.bench.to_array(),"progress":self.progress,"parts":parts,
            "built":self.built(),"claimed":self.claimed})
    }
}

#[derive(Component)]
enum Object {
    Table,
    Result,
    Part(usize),
}

fn setup(
    mut commands: Commands,
    server: Res<AssetServer>,
    game: Res<GameDefinition>,
    layout: Res<Layout>,
) {
    let mut spawn = |object, prop: &Prop| {
        if let Some(path) = native_scene(&game, &prop.model) {
            commands.spawn((
                object,
                WorldAssetRoot(server.load(path.clone())),
                prop.pose,
                Visibility::Hidden,
            ));
        }
    };
    if let Some(table) = &layout.table {
        spawn(Object::Table, table);
    }
    if let Some(result) = &layout.result {
        spawn(Object::Result, result);
    }
    for (index, part) in layout.parts.iter().enumerate() {
        spawn(Object::Part(index), part);
    }
}

fn visibility(survival: Res<Survival>, mut objects: Query<(&Object, &mut Visibility)>) {
    let bench = &survival.workbench;
    for (object, mut visibility) in &mut objects {
        let show = match object {
            Object::Table => true,
            Object::Result => bench.built() && bench.claimed.is_none(),
            Object::Part(i) => bench.parts[*i] == Stage::Loose,
        };
        visibility.set_if_neq(if show {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

pub(super) fn install(app: &mut App, headless: bool) {
    if let Some(layout) = Layout::load(app.world().resource::<GameDefinition>()) {
        app.insert_resource(layout);
        if !headless {
            app.add_systems(Startup, setup)
                .add_systems(Update, visibility);
        }
    }
}

#[test]
fn two_builders_can_install_concurrently_but_only_one_claims() {
    let mut game = crate::test_support::armed_game();
    let mut gun = crate::test_support::weapon("weapon.c96_zm").clone();
    gun.id = WeaponId("weapon.slipgun_zm".into());
    game.content.weapons.push(gun);
    let layout = Layout {
        bench: Vec3::ZERO,
        table: None,
        result: None,
        parts: std::array::from_fn(|index| Prop {
            model: format!("part{index}"),
            pose: Transform::from_xyz((index + 1) as f32 * 10., 0., 0.),
        }),
    };
    let mut players = [0, 1].map(|id| Survivor::new(id, id.to_string(), &game));
    let mut bench = Workbench::default();
    for pair in 0..2 {
        for (index, player) in players.iter_mut().enumerate() {
            let i = pair * 2 + index;
            let pos = layout.parts[i].pose.translation;
            assert!(bench.interact(&game, &layout, player, pos, true, 0.));
            assert!(bench.parts[i] == Stage::Carried(player.id));
        }
        for player in &mut players {
            // Direct bench calls skip the host's normal weapon update. Let
            // the starter finish raising while these players install parts.
            player.inventory.tick(1.5, default(), &game.content.weapons);
            assert!(bench.interact(&game, &layout, player, layout.bench, true, 1.5));
        }
        assert_eq!(bench.progress[..2], [1.5, 1.5]);
        bench.interact(&game, &layout, &mut players[0], layout.bench, false, 0.);
        assert_eq!(bench.progress[..2], [0., 1.5]);
        for player in &mut players {
            bench.interact(&game, &layout, player, layout.bench, true, 1.5);
        }
        assert!(bench.parts[pair * 2] == Stage::Carried(0));
        assert!(bench.parts[pair * 2 + 1] == Stage::Installed);
        bench.interact(&game, &layout, &mut players[0], layout.bench, true, 1.5);
    }
    assert!(bench.built() && bench.valid());
    for player in &mut players {
        bench.interact(&game, &layout, player, layout.bench, true, 0.);
    }
    assert_eq!(bench.claimed, Some(0));
    assert!(
        players[0]
            .inventory
            .owned_ids()
            .any(|id| id.0 == "weapon.slipgun_zm")
    );
    assert!(
        !players[1]
            .inventory
            .owned_ids()
            .any(|id| id.0 == "weapon.slipgun_zm")
    );
    bench.release(0);
    assert!(bench.claimed.is_none());
}
