mod box_prize;

use crate::animation::{BlendGraphHandle, BlendNodeIndex};
use crate::{
    GameState,
    assets::GameDefinition,
    gameplay::{GameStep, Session, SessionEntity},
    input::GameInput,
    interactions::{InteractionFocus, InteractionRejection},
    life::{LifeState, Vitality},
    maps::MapId,
    origins::content::{DamageCategory, WeaponId},
    player::Player,
    weapons::{AmmoSnapshot, WeaponAction, WeaponInventory},
};
use avian3d::prelude::*;
use bevy::prelude::*;
use bevy::world_serialization::WorldAssetRoot;

mod box_bear;

#[derive(Clone, serde::Deserialize)]
pub(crate) struct StationLayout {
    pub(crate) boxes: Vec<Site>,
    pub(crate) pack: Site,
    pub(crate) weapons: Vec<WeaponId>,
}

#[derive(Clone, serde::Deserialize)]
pub(crate) struct Site {
    pub(crate) position: [f32; 3],
    pub(crate) yaw: f32,
}
impl Site {
    fn pose(&self) -> Transform {
        Transform::from_translation(Vec3::from_array(self.position))
            .with_rotation(Quat::from_rotation_y(self.yaw))
    }
}

const BOX_POSITIONS: [[f32; 3]; 6] = [
    [9.144, -3.2512, -64.6176],
    [73.66, -9.3472, -140.208],
    [-13.4112, -8.9408, -97.3328],
    [52.2224, 2.9972, -11.5824],
    [-72.5424, 5.8928, -4.4704],
    [28.448, 7.6708, 69.088],
];
const BOX_GENERATORS: [u32; 6] = [3, 1, 2, 4, 5, 6];
const BOX_YAWS: [f32; 6] = [0., 0., 90., 0., 90., 285.];
// Origins cycles the preview for 3.9 seconds, waits half a second, then
// places the reward on the next 100 ms step.
const BOX_ROLL: f32 = 4.5;
const BOX_HOLD: f32 = 12.;
// One second for the native close clip, then one more before reuse.
const BOX_RESET: f32 = 2.;
pub(crate) fn pack_tray(map: MapId) -> Vec3 {
    (match map {
        MapId::Origins | MapId::DeadAir => Vec3::new(0., 34., 24.),
        _ => Vec3::new(0., 47., 25.),
    }) * 0.0254
}

fn upgrade_seconds(map: MapId) -> f32 {
    // Highrise waits for the entire platform-relative feed animation.
    match map {
        MapId::Origins | MapId::DeadAir => 3.35,
        MapId::DieRise => 4.35,
        MapId::TranZit | MapId::Buried => 3.85,
    }
}

fn tray_position(map: MapId, extension: f32) -> Vec3 {
    let offset = pack_tray(map);
    offset.with_z(offset.z * extension.clamp(0., 1.))
}

#[derive(Component, Default)]
#[require(crate::animation::SceneClips)]
struct PackVisual {
    assembled: usize,
    parts: [Option<BlendNodeIndex>; 6],
    glow: Option<Entity>,
    pickup: Option<Entity>,
    deposit: Option<Entity>,
    timer: Option<Entity>,
}

fn pack_model<'a>(game: &'a GameDefinition, weapon: &WeaponId) -> &'a String {
    let pickup = game
        .content
        .weapon(weapon)
        .and_then(|w| w.pickup.as_ref())
        .expect("Pack-a-Punch weapon pickup");
    game.content
        .presentation(pickup)
        .and_then(|p| p.scene.as_ref())
        .expect("Pack-a-Punch weapon model")
}

fn present_pack(
    mut commands: Commands,
    game: Res<GameDefinition>,
    stations: Res<Stations>,
    generators: Res<crate::generators::Generators>,
    mut assets: crate::animation::ClipAssets,
    mut visibility: Query<&mut Visibility>,
    mut poses: Query<&mut Transform>,
    mut machine: Query<(
        Entity,
        &mut PackVisual,
        &WorldAssetRoot,
        &mut crate::animation::SceneClips,
        &mut AnimationPlayer,
        &mut BlendGraphHandle,
    )>,
) {
    let Ok((entity, mut visual, source, mut clips, mut player, mut graph)) = machine.single_mut()
    else {
        return;
    };
    if !clips.ready {
        return;
    }
    let map = game.map;
    if map.assets() != MapId::Origins {
        let input = match &stations.upgrade {
            UpgradePhase::Processing {
                current, remaining, ..
            } if *remaining > 3. => Some((current, upgrade_seconds(map) - remaining)),
            _ => None,
        };
        if let Some((weapon, elapsed)) = input {
            let pose = Transform::from_translation(tray_position(map, 2. - elapsed * 2.))
                .with_rotation(Quat::from_rotation_y(
                    std::f32::consts::PI * (1. - elapsed / 0.35).max(0.),
                ));
            if let Some(e) = visual.deposit {
                if let Ok(mut transform) = poses.get_mut(e) {
                    transform.set_if_neq(pose);
                }
            } else {
                let scene = pack_model(&game, weapon);
                visual.deposit = Some(
                    commands
                        .spawn((
                            ChildOf(entity),
                            WorldAssetRoot(assets.server.load(scene.clone())),
                            pose,
                            Visibility::Inherited,
                        ))
                        .id(),
                );
            }
        } else if let Some(e) = visual.deposit.take() {
            commands.entity(e).despawn();
        }
    }
    match (&stations.upgrade, visual.pickup) {
        (UpgradePhase::Processing { weapon, .. } | UpgradePhase::Ready { weapon, .. }, None) => {
            let scene = pack_model(&game, weapon);
            let mut pickup = commands.spawn((
                ChildOf(entity),
                crate::presentation::camo::PackCamo,
                WorldAssetRoot(assets.server.load(scene.clone())),
                Transform::from_translation(pack_tray(map)),
                Visibility::Hidden,
            ));
            crate::weapons::dead_air::decorate(&mut pickup, weapon);
            visual.pickup = Some(pickup.id());
        }
        (UpgradePhase::Ready { remaining, .. }, Some(pickup)) => {
            if map.assets() != MapId::Origins
                && let Ok(mut pose) = poses.get_mut(pickup)
            {
                let elapsed = 15. - remaining;
                let extension = (elapsed * 2.).min(1. - (elapsed - 0.5) / 15.);
                pose.translation = tray_position(map, extension);
            }
            let mut shown = visibility.get_mut(pickup).expect("Pack-a-Punch pickup");
            if shown.set_if_neq(Visibility::Inherited) {
                if map.assets() != MapId::Origins {
                    visual.timer = Some(crate::audio::emit_loop(
                        &mut commands,
                        "zmb_perks_packa_ticktock",
                        crate::audio::SoundSource::attached(entity),
                    ));
                }
                crate::audio::emit(
                    &mut commands,
                    "zmb_perks_packa_ready",
                    crate::audio::SoundSource::attached(entity),
                );
            }
        }
        (UpgradePhase::Idle, Some(pickup)) => {
            if let Some(timer) = visual.timer.take() {
                crate::audio::fade_out(&mut commands, timer, 0.05);
            }
            commands.entity(pickup).despawn();
            visual.pickup = None;
        }
        _ => {}
    }
    let count = if map == MapId::DeadAir {
        6
    } else if game.stations.is_some() {
        return;
    } else {
        generators.active_count()
    };
    if count < 6 {
        if let Some(glow) = visual.glow.take() {
            commands.entity(glow).despawn();
        }
    } else if visual.glow.is_none()
        && visual.assembled == 6
        && visual.parts.iter().all(|part| {
            part.and_then(|node| player.animation(node))
                .is_some_and(|clip| clip.is_finished())
        })
    {
        let scene = crate::assets::native_scene(&game, "p6_zm_tm_packapunch_glow")
            .expect("Origins Pack-a-Punch glow");
        visual.glow = Some(
            commands
                .spawn((
                    ChildOf(entity),
                    WorldAssetRoot(assets.server.load(scene.clone())),
                    Transform::IDENTITY,
                    Visibility::Inherited,
                ))
                .id(),
        );
    }
    if visual.assembled == count {
        return;
    }
    let scene = source.0.path().expect("Pack-a-Punch scene");
    let paths = &game.scene_models[scene.path().to_str().expect("Pack-a-Punch scene path")].clips;
    while visual.assembled != count {
        let (part, action, next) = if count > visual.assembled {
            (visual.assembled, "packapunch", visual.assembled + 1)
        } else {
            (visual.assembled - 1, "pack_return", visual.assembled - 1)
        };
        let name = format!("fxanim_zom_tomb_{action}_pc{}_anim", part + 1);
        let path = paths[&name].as_deref().expect("Pack-a-Punch piece clip");
        let Some((node, _)) = clips.node(path, &mut graph, &mut assets) else {
            return;
        };
        if let Some(old) = visual.parts[part].replace(node) {
            player.stop(old);
        }
        player.start(node);
        visual.assembled = next;
    }
}

mod box_marker;

#[derive(Clone, Copy, PartialEq)]
enum BoxPose {
    Closed,
    Open,
    Leaving,
}

#[derive(Component)]
#[require(crate::animation::SceneClips, box_power::Ambience)]
pub(crate) struct BoxVisual {
    index: usize,
    pose: BoxPose,
    elapsed: f32,
    open_seconds: Option<f32>,
    prize: box_prize::Display,
}
impl BoxVisual {
    pub(crate) fn new(index: usize) -> Self {
        Self {
            index,
            pose: BoxPose::Closed,
            elapsed: f32::MAX,
            open_seconds: None,
            prize: default(),
        }
    }

    fn set_pose(&mut self, commands: &mut Commands, site: Entity, next: BoxPose, map: MapId) {
        if self.pose == next {
            return;
        }
        let source = crate::audio::SoundSource::attached(site);
        if next == BoxPose::Leaving {
            if map.assets() == MapId::Origins {
                crate::native_fx::attach(
                    commands,
                    "maps/zombie_tomb/fx_tomb_magicbox_leave",
                    site,
                    Transform::IDENTITY,
                );
                crate::audio::emit(commands, "zmb_hellbox_rise", source);
            }
            for alias in ["zmb_box_move", "zmb_whoosh"] {
                crate::audio::emit(commands, alias, source);
            }
        } else if self.pose == BoxPose::Leaving {
            crate::audio::emit(commands, "zmb_box_poof", source);
        }
        self.pose = next;
        self.elapsed = 0.;
    }
}

#[test]
fn mystery_box_leaves_one_effect_at_the_departing_station() {
    let mut world = World::new();
    let old = world.spawn_empty().id();
    let new = world.spawn_empty().id();
    let mut visual = BoxVisual::new(2);
    let mut tick = |map, pose| {
        visual.set_pose(&mut world.commands(), old, pose, map);
        world.flush();
        let count = world
            .get::<Children>(old)
            .map_or(0, |children| children.len());
        assert!(world.get::<Children>(new).is_none());
        let sounds = world
            .query::<&crate::audio::SoundRequest>()
            .iter(&world)
            .count();
        (count, sounds)
    };
    assert_eq!(tick(MapId::Origins, BoxPose::Open), (0, 0));
    assert_eq!(tick(MapId::Origins, BoxPose::Closed), (0, 0));
    assert_eq!(tick(MapId::Origins, BoxPose::Open), (0, 0));
    assert_eq!(tick(MapId::Origins, BoxPose::Leaving), (1, 3));
    assert_eq!(tick(MapId::Origins, BoxPose::Leaving), (1, 3));
    assert_eq!(tick(MapId::Origins, BoxPose::Closed), (1, 4));
    assert_eq!(tick(MapId::Origins, BoxPose::Closed), (1, 4));
    assert_eq!(tick(MapId::TranZit, BoxPose::Leaving), (1, 6));
    assert_eq!(tick(MapId::TranZit, BoxPose::Closed), (1, 7));
}

pub(crate) fn present_boxes(
    mut commands: Commands,
    time: Res<Time>,
    game: Res<GameDefinition>,
    stations: Res<Stations>,
    effects: Res<crate::powerups::PowerupEffects>,
    mut assets: crate::animation::ClipAssets,
    mut boxes: Query<(
        &mut BoxVisual,
        &WorldAssetRoot,
        &mut Visibility,
        &mut crate::animation::SceneClips,
        &mut AnimationPlayer,
        &mut BlendGraphHandle,
        &ChildOf,
    )>,
) {
    for (mut visual, source, mut visibility, mut clips, mut player, mut graph, parent) in &mut boxes
    {
        let Some(phase) = stations.boxes.get(visual.index) else {
            continue;
        };
        let desired = match phase {
            BoxPhase::Rolling { .. } | BoxPhase::Reward { .. } => BoxPose::Open,
            // Keep the lid open while the bear spins in front of it.
            BoxPhase::Relocating { remaining } if *remaining > box_bear::LEAVE => BoxPose::Open,
            BoxPhase::Relocating { .. } => BoxPose::Leaving,
            BoxPhase::Idle | BoxPhase::Closing { .. } => BoxPose::Closed,
        };
        visual.set_pose(&mut commands, parent.parent(), desired, game.map);
        let visible = visual.index >= stations.sites
            || stations.normal_box == visual.index
            || effects.fire_sale > 0.
            || !matches!(phase, BoxPhase::Idle);
        if !visible || !clips.ready {
            *visibility = Visibility::Hidden;
            continue;
        }
        let name = match (game.map.assets(), desired) {
            (MapId::Origins, BoxPose::Open) => "o_zombie_dlc4_magic_box_open",
            (MapId::Origins, BoxPose::Closed) => "o_zombie_dlc4_magic_box_close",
            (MapId::Origins, BoxPose::Leaving) => "o_zombie_dlc4_magic_box_leave",
            (_, BoxPose::Open) => "o_zombie_magic_box_open",
            (_, BoxPose::Closed) => "o_zombie_magic_box_close",
            (_, BoxPose::Leaving) => "o_zombie_magic_box_leave",
        };
        let scene = source.0.path().expect("Mystery Box scene");
        let paths =
            &game.scene_models[scene.path().to_str().expect("Mystery Box scene path")].clips;
        let path = paths[name]
            .as_deref()
            .expect("Mystery Box source animation");
        let duration = if desired == BoxPose::Open {
            visual.open_seconds
        } else {
            None
        };
        let Some(duration) = duration.or_else(|| {
            clips
                .node(path, &mut graph, &mut assets)
                .map(|(_, duration)| duration)
        }) else {
            *visibility = Visibility::Hidden;
            continue;
        };
        if desired == BoxPose::Open {
            visual.open_seconds = Some(duration);
        }
        let (path, elapsed, looping) = if game.map.assets() == MapId::Origins
            && desired == BoxPose::Open
            && visual.elapsed >= duration
        {
            (
                paths["o_zombie_dlc4_magic_box_open_idle"]
                    .as_deref()
                    .expect("Mystery Box open idle"),
                visual.elapsed - duration,
                true,
            )
        } else {
            (path, visual.elapsed.min(duration), false)
        };
        *visibility = if clips.sample(path, elapsed, looping, &mut player, &mut graph, &mut assets)
        {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        visual.elapsed += time.delta_secs();
    }
}
mod open_fx;
pub(crate) const BOX_WEAPONS: &[&str] = &[
    "hamr_zm",
    "mg08_zm",
    "type95_zm",
    "galil_zm",
    "fnfal_zm",
    "scar_zm",
    "ksg_zm",
    "srm1216_zm",
    "ak74u_extclip_zm",
    "pdw57_zm",
    "thompson_zm",
    "qcw05_zm",
    "mp40_stalker_zm",
    "evoskorpion_zm",
    "dsr50_zm",
    "beretta93r_extclip_zm",
    "kard_zm",
    "python_zm",
    "fivesevendw_zm",
    "m32_zm",
    "cymbal_monkey_zm",
    "ray_gun_zm",
    "raygun_mark2_zm",
];
mod box_power;

#[derive(Component, Clone, Copy)]
pub(crate) enum Station {
    Box(usize),
    PackAPunch,
}
#[derive(Clone)]
enum BoxPhase {
    Idle,
    Rolling {
        owner: Entity,
        weapon: WeaponId,
        remaining: f32,
        teddy: bool,
        normal: bool,
        refund: u32,
    },
    Reward {
        owner: Entity,
        weapon: WeaponId,
        remaining: f32,
        normal: bool,
    },
    Closing {
        remaining: f32,
    },
    Relocating {
        remaining: f32,
    },
}
#[derive(Clone)]
enum UpgradePhase {
    Idle,
    Processing {
        owner: Entity,
        current: WeaponId,
        weapon: WeaponId,
        remaining: f32,
    },
    Ready {
        owner: Entity,
        weapon: WeaponId,
        remaining: f32,
    },
}
#[derive(Resource)]
pub struct Stations {
    pub normal_box: usize,
    pub(crate) sloth_locked: bool,
    pub moves: u32,
    pub uses: u32,
    pub purchases: u32,
    pub collections: u32,
    sites: usize,
    boxes: Vec<BoxPhase>,
    free_boxes: Vec<usize>,
    upgrade: UpgradePhase,
    attachment: Option<String>,
    deposited: Option<AmmoSnapshot>,
    latched: bool,
}
impl Default for Stations {
    fn default() -> Self {
        Self {
            normal_box: 0,
            sloth_locked: false,
            moves: 0,
            uses: 0,
            purchases: 0,
            collections: 0,
            sites: BOX_POSITIONS.len(),
            boxes: vec![BoxPhase::Idle; BOX_POSITIONS.len()],
            free_boxes: Vec::new(),
            upgrade: UpgradePhase::Idle,
            attachment: None,
            deposited: None,
            latched: false,
        }
    }
}
impl Stations {
    pub(crate) fn sloth_box(&self, index: usize) -> Option<bool> {
        if index >= self.sites {
            return None;
        }
        match self.boxes.get(index)? {
            BoxPhase::Idle => Some(false),
            BoxPhase::Reward { .. } => Some(true),
            _ => None,
        }
    }

    pub(crate) fn sloth_lock(&mut self, index: usize) -> bool {
        if self.normal_box != index || self.sloth_box(index) != Some(false) {
            return false;
        }
        // The native lock disables relocation for the rest of the match.
        self.sloth_locked = true;
        true
    }

    pub(crate) fn sloth_reroll(
        &mut self,
        index: usize,
        session: &mut Session,
        game: &GameDefinition,
        inventory: &crate::weapons::WeaponInventory,
        tactical: &crate::equipment::TacticalInventory,
    ) -> bool {
        let Some(BoxPhase::Reward { owner, normal, .. }) = self.boxes.get(index) else {
            return false;
        };
        let candidates = box_candidates(game, inventory, tactical, session.round, false);
        let Some(weapon) = roll(&candidates, session) else {
            return false;
        };
        self.boxes[index] = BoxPhase::Rolling {
            owner: *owner,
            weapon,
            remaining: BOX_ROLL,
            normal: *normal,
            teddy: false,
            refund: 0,
        };
        true
    }

    pub(crate) fn pack_busy(&self) -> bool {
        !matches!(self.upgrade, UpgradePhase::Idle)
    }
    pub(crate) fn add_sandbox_box(&mut self) -> usize {
        if let Some(index) = self.free_boxes.pop() {
            return index;
        }
        let index = self.boxes.len();
        self.boxes.push(BoxPhase::Idle);
        index
    }
    pub(crate) fn remove_sandbox_box(&mut self, index: usize) {
        if index >= self.sites && index < self.boxes.len() && !self.free_boxes.contains(&index) {
            self.boxes[index] = BoxPhase::Idle;
            self.free_boxes.push(index);
        }
    }
}
fn attachments(id: &WeaponId) -> (&'static str, &'static [&'static str]) {
    match id.0.strip_prefix("weapon.").unwrap_or(&id.0) {
        "ak74u_upgraded_zm" => ("reflex", &[]),
        "fnfal_upgraded_zm" => ("reflex", &[]),
        "galil_upgraded_zm" => ("reflex", &[]),
        "barretm82_upgraded_zm" => ("vzoom", &[]),
        "judge_upgraded_zm" => ("none", &["extbarrel", "dualclip_judge", "dw"]),
        "kard_upgraded_zm" => ("none", &["extbarrel", "dualclip"]),
        "fiveseven_upgraded_zm" => ("none", &["extbarrel", "dualclip"]),
        "beretta93r_upgraded_zm" => ("none", &["extbarrel", "dualclip"]),
        "qcw05_upgraded_zm" => ("none", &["reflex", "grip", "dualclip", "sf"]),
        "870mcs_upgraded_zm" => ("none", &["reflex", "extbarrel"]),
        "saiga12_upgraded_zm" => ("none", &["reflex", "extbarrel"]),
        "srm1216_upgraded_zm" => ("none", &["reflex", "extbarrel"]),
        "saritch_upgraded_zm" => ("dualoptic", &["reflex", "rangefinder", "mms"]),
        "xm8_upgraded_zm" => ("reflex", &["longbreath", "rangefinder", "gl", "mms"]),
        "type95_upgraded_zm" => ("reflex", &["longbreath", "rangefinder", "gl", "mms"]),
        "tar21_upgraded_zm" => ("reflex", &["longbreath", "rangefinder", "gl", "mms"]),
        "hamr_upgraded_zm" => ("none", &["reflex", "grip", "acog"]),
        "dsr50_upgraded_zm" => ("vzoom", &["is", "silencer", "vzoom"]),
        "hk416_upgraded_zm" => ("reflex", &["longbreath", "rangefinder", "mms"]),
        "lsat_upgraded_zm" => ("rangefinder", &["reflex", "grip", "acog"]),
        "an94_upgraded_zm" => ("reflex", &["grip", "rangefinder", "mms"]),
        "pdw57_upgraded_zm" => ("none", &["reflex", "rangefinder", "mms"]),
        "svu_upgraded_zm" => ("vzoom", &[]),
        "ballista_upgraded_zm" => ("acog", &["is", "acog"]),
        "ksg_upgraded_zm" => ("reflex", &[]),
        "evoskorpion_upgraded_zm" => ("reflex", &["rangefinder", "dualclip", "reflex"]),
        "scar_upgraded_zm" => ("reflex", &["rangefinder", "dualclip", "acog"]),
        "ak74u_extclip_upgraded_zm" => ("reflex", &[]),
        "beretta93r_extclip_upgraded_zm" => ("none", &["extbarrel", "dualclip"]),
        _ => ("none", &[]),
    }
}
pub struct StationPlugin;
impl Plugin for StationPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            box_prize::present
                .after(present_boxes)
                .run_if(in_state(GameState::Playing)),
        );
        app.init_resource::<Stations>()
            .add_systems(
                Update,
                box_bear::present.run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                Update,
                (present_boxes, present_pack).run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                Update,
                box_power::present
                    .run_if(crate::maps::origins_only)
                    .after(present_boxes)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                OnEnter(GameState::StartingSession),
                setup.in_set(crate::session::SessionSetup::World),
            )
            .add_systems(Update, box_runes.run_if(in_state(GameState::Playing)))
            .add_systems(
                FixedUpdate,
                select_interaction.in_set(crate::interactions::SelectInteraction),
            )
            .add_systems(
                Update,
                open_fx::present
                    .run_if(crate::maps::origins_only)
                    .after(present_boxes)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                FixedUpdate,
                (tick, interact)
                    .chain()
                    .in_set(GameStep::Interactions)
                    .after(crate::interactions::interact)
                    .run_if(in_state(GameState::Playing)),
            );
        app.add_systems(
            Update,
            box_marker::present
                .after(present_boxes)
                .run_if(in_state(GameState::Playing)),
        );
    }
}
pub(crate) fn box_model(map: MapId) -> &'static str {
    match map {
        MapId::Origins | MapId::DeadAir => "p6_anim_zm_tm_magic_box",
        _ => "p6_anim_zm_magic_box",
    }
}

fn setup(
    mut commands: Commands,
    mut stations: ResMut<Stations>,
    mut session: ResMut<Session>,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
) {
    *stations = Stations::default();
    let scene = crate::assets::native_scene(&game, box_model(game.map)).expect("Mystery Box model");
    if let Some(sites) = &game.stations {
        stations.sites = sites.boxes.len();
        stations.boxes = vec![BoxPhase::Idle; stations.sites];
        for (index, site) in sites.boxes.iter().enumerate() {
            commands
                .spawn((
                    Station::Box(index),
                    SessionEntity,
                    site.pose(),
                    Visibility::Inherited,
                ))
                .with_children(|parent| {
                    parent.spawn((
                        BoxVisual::new(index),
                        WorldAssetRoot(server.load(scene.clone())),
                        Transform::IDENTITY,
                        Visibility::Hidden,
                    ));
                });
        }
        let model = if game.map == MapId::DeadAir {
            "p6_zm_tm_packapunch"
        } else {
            "p6_anim_zm_buildable_pap"
        };
        let scene = crate::assets::native_scene(&game, model).expect("Pack-a-Punch model");
        commands.spawn((
            Station::PackAPunch,
            SessionEntity,
            PackVisual::default(),
            WorldAssetRoot(server.load(scene.clone())),
            sites.pack.pose(),
            Visibility::Inherited,
        ));
        return;
    }
    stations.normal_box = [0, 2][session.random() as usize % 2];
    for (index, position) in BOX_POSITIONS.iter().enumerate() {
        let generator = game
            .content
            .generators
            .iter()
            .find(|g| g.number as u32 == BOX_GENERATORS[index])
            .expect("Origins Mystery Box generator");
        commands
            .spawn((
                Station::Box(index),
                SessionEntity,
                Transform::from_translation(Vec3::from_array(*position))
                    .with_rotation(Quat::from_rotation_y(BOX_YAWS[index].to_radians())),
                Visibility::Inherited,
            ))
            .with_children(|parent| {
                parent.spawn((
                    BoxVisual::new(index),
                    BoxRunes(generator.id.clone()),
                    WorldAssetRoot(server.load(scene.clone())),
                    Transform::IDENTITY,
                    Visibility::Hidden,
                ));
            });
    }
    let scene = crate::assets::native_scene(&game, "p6_zm_tm_packapunch")
        .expect("Origins Pack-a-Punch model");
    commands.spawn((
        Station::PackAPunch,
        SessionEntity,
        PackVisual::default(),
        WorldAssetRoot(server.load(scene.clone())),
        Transform::from_xyz(-0.1397, 8.5217, 0.2159)
            .with_rotation(Quat::from_rotation_y(270_f32.to_radians())),
        Visibility::Inherited,
    ));
}

// The crystal material consumes the Y lane of ScriptVector0 on the animated model.
#[derive(Component)]
#[require(crate::presentation::cues::CueParameters)]
struct BoxRunes(crate::origins::ContentId);

fn box_runes(
    generators: Res<crate::generators::Generators>,
    mut boxes: Query<(&BoxRunes, &mut crate::presentation::cues::CueParameters)>,
) {
    for (site, inputs) in &mut boxes {
        let value = if generators.powered(&site.0) { 1. } else { 0. };
        inputs
            .map_unchanged(|cue| &mut cue.vectors[0].y)
            .set_if_neq(value);
    }
}

#[test]
fn mystery_box_runes_follow_only_their_generator_and_reset_on_power_loss() {
    use crate::generators::{Capture, GeneratorState, Generators};
    use crate::origins::ContentId;
    use crate::presentation::cues::CueParameters;

    let mut app = App::new();
    app.init_resource::<Generators>()
        .add_systems(Update, box_runes);
    let local = ContentId("generator.local".into());
    let other = ContentId("generator.other".into());
    let a = app.world_mut().spawn(BoxRunes(local.clone())).id();
    let b = app.world_mut().spawn(BoxRunes(other)).id();
    let tick = |app: &mut App, state| {
        let mut site = Capture::default();
        site.state = state;
        app.world_mut()
            .resource_mut::<Generators>()
            .sites
            .insert(local.clone(), site);
        app.update();
        [a, b].map(|entity| {
            let inputs = app.world().get::<CueParameters>(entity).unwrap();
            assert_eq!(inputs.vectors[1..], [Vec4::ZERO; 3]);
            inputs.vectors[0].to_array()
        })
    };
    assert_eq!(tick(&mut app, GeneratorState::Capturing), [[0.; 4]; 2]);
    assert_eq!(
        tick(&mut app, GeneratorState::Active),
        [[0., 1., 0., 0.], [0.; 4]]
    );
    assert_eq!(tick(&mut app, GeneratorState::Disabled), [[0.; 4]; 2]);
}

fn tick(
    time: Res<Time<Fixed>>,
    mut stations: ResMut<Stations>,
    mut session: ResMut<Session>,
    mut digging: ResMut<crate::environment::digging::Digging>,
) {
    let dt = time.delta_secs();
    for index in 0..stations.boxes.len() {
        stations.boxes[index] = match std::mem::replace(&mut stations.boxes[index], BoxPhase::Idle)
        {
            BoxPhase::Rolling {
                owner,
                weapon,
                mut remaining,
                teddy,
                normal,
                refund,
            } => {
                remaining -= dt;
                if remaining > 0. {
                    BoxPhase::Rolling {
                        owner,
                        weapon,
                        remaining,
                        teddy,
                        normal,
                        refund,
                    }
                } else if teddy {
                    session.points = session.points.saturating_add(refund);
                    BoxPhase::Relocating {
                        remaining: box_bear::RELOCATION,
                    }
                } else {
                    BoxPhase::Reward {
                        owner,
                        weapon,
                        remaining: BOX_HOLD + remaining,
                        normal,
                    }
                }
            }
            BoxPhase::Reward {
                owner,
                weapon,
                remaining,
                normal,
            } if remaining > dt => BoxPhase::Reward {
                owner,
                weapon,
                remaining: remaining - dt,
                normal,
            },
            BoxPhase::Reward { normal, .. } => {
                stations.uses += u32::from(normal);
                BoxPhase::Closing {
                    remaining: BOX_RESET,
                }
            }
            BoxPhase::Closing { remaining } if remaining > dt => BoxPhase::Closing {
                remaining: remaining - dt,
            },
            BoxPhase::Relocating { remaining } if remaining > dt => BoxPhase::Relocating {
                remaining: remaining - dt,
            },
            BoxPhase::Relocating { .. } => {
                stations.normal_box =
                    (index + 1 + session.random() as usize % (stations.sites - 1)) % stations.sites;
                stations.moves += 1;
                stations.uses = 0;
                digging.box_moved = true;
                BoxPhase::Idle
            }
            _ => BoxPhase::Idle,
        };
    }
    stations.upgrade = match std::mem::replace(&mut stations.upgrade, UpgradePhase::Idle) {
        UpgradePhase::Processing {
            owner,
            current,
            weapon,
            remaining,
        } if remaining > dt => UpgradePhase::Processing {
            owner,
            current,
            weapon,
            remaining: remaining - dt,
        },
        UpgradePhase::Processing { owner, weapon, .. } => UpgradePhase::Ready {
            owner,
            weapon,
            remaining: 15.,
        },
        UpgradePhase::Ready {
            owner,
            weapon,
            remaining,
        } if remaining > dt => UpgradePhase::Ready {
            owner,
            weapon,
            remaining: remaining - dt,
        },
        _ => UpgradePhase::Idle,
    };
}

#[test]
fn alternate_fire_keeps_the_parent_weapon_out_of_the_box() {
    let game = crate::test_support::armed_game();
    let candidates = |inv: &WeaponInventory| box_candidates(&game, inv, &default(), 1, false);
    for (name, attachment) in [("type95", "gl"), ("qcw05", "sf")] {
        let mut inventory = WeaponInventory::default();
        let rifle = game
            .content
            .weapons
            .iter()
            .find(|w| w.id.0 == format!("weapon.{name}_upgraded_zm"))
            .unwrap();
        assert!(
            candidates(&inventory)
                .iter()
                .any(|(id, _)| id.0 == format!("weapon.{name}_zm"))
        );
        inventory.grant(rifle).unwrap();
        inventory.set_attachment(&rifle.id, Some(attachment.into()));
        let expected = candidates(&inventory);
        assert!(inventory.toggle_staff_mode(&game.content.weapons));
        inventory.cancel_action();
        let alternate = inventory.active().unwrap().definition.clone();
        assert_ne!(alternate, rifle.id);
        assert_eq!(candidates(&inventory), expected);
        assert!(matches!(
            inventory.receive(rifle),
            Err(crate::weapons::InventoryError::AlreadyOwned)
        ));
        assert_eq!(inventory.active().unwrap().definition, alternate);
    }
}

fn box_weapons(
    game: &GameDefinition,
    beacon_unlocked: bool,
) -> impl Iterator<Item = &crate::origins::WeaponDefinition> {
    let origins = if game.stations.is_none() {
        BOX_WEAPONS
    } else {
        &[]
    };
    origins
        .iter()
        .copied()
        .chain(game.stations.iter().flat_map(|layout| {
            layout
                .weapons
                .iter()
                .map(|id| id.0.trim_start_matches("weapon."))
        }))
        .chain((game.stations.is_none() && beacon_unlocked).then_some("beacon_zm"))
        .filter_map(|id| {
            game.content
                .weapons
                .iter()
                .find(|w| w.id.0.trim_start_matches("weapon.") == id)
        })
}

fn box_candidates(
    definition: &GameDefinition,
    inventory: &WeaponInventory,
    tactical: &crate::equipment::TacticalInventory,
    round: u32,
    beacon_unlocked: bool,
) -> Vec<(WeaponId, u32)> {
    let ray_owned = inventory
        .owned_ids()
        .any(|id| id.0.starts_with("weapon.ray_gun") || id.0.starts_with("weapon.raygun_mark2"));
    box_weapons(definition, beacon_unlocked)
        .filter_map(|weapon| {
            let id = weapon.id.0.trim_start_matches("weapon.");
            if inventory
                .owned_ids()
                .any(|id| *id == weapon.id || weapon.upgraded.as_ref() == Some(id))
            {
                return None;
            }
            if ray_owned && matches!(id, "ray_gun_zm" | "raygun_mark2_zm") {
                return None;
            }
            let weight = if id == "cymbal_monkey_zm" {
                if tactical
                    .0
                    .as_ref()
                    .is_some_and(|t| t.definition == weapon.id)
                {
                    1
                } else if round < 10 {
                    3
                } else {
                    5
                }
            } else {
                1
            };
            Some((weapon.id.clone(), weight))
        })
        .collect()
}
fn roll(candidates: &[(WeaponId, u32)], session: &mut Session) -> Option<WeaponId> {
    let total: u32 = candidates.iter().map(|(_, weight)| weight).sum();
    if total == 0 {
        return None;
    }
    loop {
        let mut pick = session.random() % total;
        for (weapon, weight) in candidates {
            if pick < *weight {
                if weapon.0 == "weapon.raygun_mark2_zm" && session.random() % 100 >= 33 {
                    break;
                }
                return Some(weapon.clone());
            }
            pick -= weight;
        }
    }
}
#[test]
fn box_holds_the_prize_and_closes_before_another_purchase() {
    use bevy::ecs::system::RunSystemOnce;

    let mut world = World::new();
    world.init_resource::<Time<Fixed>>();
    world.init_resource::<Session>();
    world.init_resource::<Stations>();
    world.init_resource::<crate::environment::digging::Digging>();
    world.resource_mut::<Stations>().boxes[0] = BoxPhase::Rolling {
        owner: Entity::PLACEHOLDER,
        weapon: WeaponId("weapon.scar_zm".into()),
        remaining: BOX_ROLL,
        teddy: false,
        normal: true,
        refund: 950,
    };
    let advance = |world: &mut World, seconds: f32| {
        world
            .resource_mut::<Time<Fixed>>()
            .advance_by(std::time::Duration::from_secs_f32(seconds));
        world.run_system_once(tick).unwrap();
        world.resource::<Stations>().boxes[0].clone()
    };
    assert!(matches!(
        advance(&mut world, 4.25),
        BoxPhase::Rolling { .. }
    ));
    assert!(matches!(advance(&mut world, 0.25), BoxPhase::Reward { .. }));
    assert!(matches!(
        advance(&mut world, 11.75),
        BoxPhase::Reward { .. }
    ));
    assert!(matches!(
        advance(&mut world, 0.25),
        BoxPhase::Closing { .. }
    ));
    assert!(matches!(
        advance(&mut world, 1.75),
        BoxPhase::Closing { .. }
    ));
    assert!(matches!(advance(&mut world, 0.25), BoxPhase::Idle));
    assert_eq!(world.resource::<Stations>().uses, 1);
}

fn select_interaction(
    game: Res<GameDefinition>,
    search: Res<crate::interactions::InteractionSearch>,
    stations: Res<Stations>,
    effects: Res<crate::powerups::PowerupEffects>,
    spatial: SpatialQuery,
    targets: Query<(Entity, &Station, &Transform), Without<crate::maps::Inaccessible>>,
) {
    for (entity, station, transform) in &targets {
        let point = match station {
            Station::PackAPunch => transform.transform_point(pack_tray(game.map)),
            Station::Box(index) => {
                if matches!(stations.boxes[*index], BoxPhase::Closing { .. })
                    || (*index < stations.sites
                        && *index != stations.normal_box
                        && effects.fire_sale <= 0.
                        && matches!(stations.boxes[*index], BoxPhase::Idle))
                {
                    continue;
                }
                transform.translation + Vec3::Y * 0.8
            }
        };
        if let Some(score) = search.visible(&spatial, point, 2.2, 0.85, 0.12) {
            search.offer(entity, score, false);
        }
    }
}

pub(crate) fn interact(
    mut commands: Commands,
    input: Res<GameInput>,
    settings: Res<crate::input::ControlSettings>,
    definition: Res<GameDefinition>,
    beacons: Res<crate::tablets::TabletProgress>,
    power: Option<Res<crate::maps::Power>>,
    assembly: Option<Res<crate::maps::Assembly>>,
    reserved: Query<(), With<crate::actions::HandReservation>>,
    effects: Res<crate::powerups::PowerupEffects>,
    generators: Res<crate::generators::Generators>,
    targets: Query<(Entity, &Station, &Transform), Without<Player>>,
    mut players: Query<
        (
            Entity,
            &Player,
            &Transform,
            &Vitality,
            &mut WeaponInventory,
            &mut crate::equipment::TacticalInventory,
            &crate::equipment::GrenadeInventory,
            &crate::mines::MineInventory,
            Has<crate::perks::PerkDrinking>,
        ),
        With<Player>,
    >,
    mut stations: ResMut<Stations>,
    mut focus: ResMut<InteractionFocus>,
    mut session: ResMut<Session>,
) {
    if stations.latched && !input.continuing_use() {
        stations.latched = false;
    }
    let Ok((player_entity, _, _, vitality, mut inventory, mut tactical, grenades, mines, drinking)) =
        players.single_mut()
    else {
        return;
    };
    if vitality.state() != LifeState::Standing {
        stations.latched = input.use_held;
        return;
    }
    let Some((entity, &station, pose)) = focus.target.and_then(|e| targets.get(e).ok()) else {
        return;
    };
    if power
        .as_ref()
        .is_some_and(|power| power.disabled(pose.translation))
    {
        focus.prompt = "Power interrupted".into();
        focus.rejection = Some(InteractionRejection::NoPower);
        return;
    }
    let sale = effects.fire_sale > 0.;
    let key = settings.label(crate::input::Action::Interact);
    let offhand_busy = tactical.busy()
        || grenades.busy()
        || mines.busy()
        || drinking
        || reserved.contains(player_entity);
    let busy = inventory.action != WeaponAction::Ready || offhand_busy;
    let take_busy = !inventory.action.ready_or_reloading() || offhand_busy;
    let pressed = input.use_held && !stations.latched;
    if pressed {
        stations.latched = true;
    }
    match station {
        Station::Box(index) => {
            let phase = stations.boxes[index].clone();
            match phase {
                BoxPhase::Idle => {
                    if !box_power::powered(index, &definition, &generators) {
                        focus.prompt = "Mystery Box requires its local generator".into();
                        focus.rejection = Some(InteractionRejection::NoPower);
                        return;
                    }
                    let price = if sale { 10 } else { 950 };
                    focus.prompt = format!("Press {key} for Mystery Box [Cost: {price}]");
                    if !pressed {
                        return;
                    }
                    if busy {
                        focus.rejection = Some(InteractionRejection::Busy);
                        return;
                    }
                    let candidates = box_candidates(
                        &definition,
                        &inventory,
                        &tactical,
                        session.round,
                        beacons.beacon_unlocked,
                    );
                    if candidates.is_empty() {
                        focus.rejection = Some(InteractionRejection::Unavailable);
                        return;
                    }

                    if let Err(error) =
                        session.purchase(price, || Ok::<_, InteractionRejection>(()))
                    {
                        focus.rejection = Some(error);
                        return;
                    }
                    let weapon = roll(&candidates, &mut session).expect("nonempty box candidates");
                    let uses = stations.uses;
                    let chance = if uses < 4 {
                        0
                    } else if stations.moves == 0 && uses >= 8 {
                        100
                    } else if uses < 8 {
                        15
                    } else if uses < 13 {
                        30
                    } else {
                        50
                    };
                    let teddy = index < stations.sites
                        && !stations.sloth_locked
                        && !sale
                        && session.random() % 100 < chance;
                    crate::audio::emit(
                        &mut commands,
                        "music_chest",
                        crate::audio::SoundSource::attached(entity),
                    );
                    stations.boxes[index] = BoxPhase::Rolling {
                        owner: player_entity,
                        weapon,
                        remaining: BOX_ROLL,
                        teddy,
                        normal: index < stations.sites && !sale,
                        refund: price,
                    };
                    stations.purchases += 1;
                    crate::audio::voice(&mut commands, "use_box", player_entity);
                    focus.accepted += 1;
                }
                BoxPhase::Reward {
                    owner,
                    weapon,
                    normal,
                    ..
                } => {
                    let Some(d) = definition.content.weapon(&weapon) else {
                        return;
                    };
                    focus.prompt = format!("Press {key} to take {}", d.name);
                    if pressed && !take_busy && owner == player_entity {
                        let accepted = if d.tactical() {
                            tactical.receive(d).is_ok()
                        } else {
                            inventory.receive(d).is_ok()
                        };
                        if accepted {
                            stations.uses += u32::from(normal);
                            stations.boxes[index] = BoxPhase::Closing {
                                remaining: BOX_RESET,
                            };
                            stations.collections += 1;
                            crate::audio::voice(&mut commands, "take_box_weapon", player_entity);
                            focus.accepted += 1;
                        } else {
                            focus.rejection = Some(InteractionRejection::Unavailable);
                        }
                    }
                }
                BoxPhase::Closing { .. } => {}
                BoxPhase::Rolling { .. } => focus.prompt = "Mystery Box rolling".into(),
                BoxPhase::Relocating { .. } => focus.prompt = "Mystery Box moving".into(),
            }
        }
        Station::PackAPunch => match stations.upgrade.clone() {
            UpgradePhase::Idle => {
                if definition.map == crate::maps::MapId::TranZit
                    && assembly
                        .as_ref()
                        .is_none_or(|a| !a.built(crate::maps::Recipe::Pack))
                {
                    focus.prompt = "Build the Pack-a-Punch machine first".into();
                    focus.rejection = Some(InteractionRejection::Unavailable);
                    return;
                }
                if power
                    .as_ref()
                    .is_some_and(|power| !power.local(pose.translation))
                {
                    focus.prompt = if definition.map == crate::maps::MapId::DeadAir {
                        "Align the three dishes to power Pack-a-Punch"
                    } else {
                        "Turn on the power first"
                    }
                    .into();
                    focus.rejection = Some(InteractionRejection::NoPower);
                    return;
                }
                if definition.stations.is_none() && generators.active_count() != 6 {
                    focus.prompt = "Pack-a-Punch requires all six generators".into();
                    focus.rejection = Some(InteractionRejection::NoPower);
                    return;
                }
                let current = inventory
                    .definition(&definition.content.weapons)
                    .filter(|d| {
                        matches!(
                            d.category,
                            DamageCategory::Bullet | DamageCategory::Explosive
                        ) && d.pickup.is_some()
                    });
                let repeat =
                    current.is_some_and(|d| attachments(&d.id).1.len() > 1 && d.upgraded.is_none());
                let Some(weapon) = current.and_then(|d| {
                    if repeat {
                        Some(&d.id)
                    } else {
                        d.upgraded.as_ref()
                    }
                }) else {
                    focus.prompt = if definition.map == crate::maps::MapId::DeadAir
                        && current.is_some_and(|d| d.id.0.ends_with("_upgraded_zm"))
                    {
                        "Already upgraded"
                    } else {
                        "This weapon cannot be Pack-a-Punched"
                    }
                    .into();
                    focus.rejection = Some(InteractionRejection::Unavailable);
                    return;
                };
                let price = if repeat { 2000 } else { 5000 };
                focus.prompt = format!("Press {key} to Pack-a-Punch [Cost: {price}]");
                if !pressed {
                    return;
                }
                if busy {
                    focus.rejection = Some(InteractionRejection::Busy);
                    return;
                }
                let old_ammo = current.and_then(|d| inventory.ammo_snapshot(d));
                let previous = inventory.attachment().to_string();
                let result = session
                    .purchase(price, || {
                        inventory
                            .deposit_active()
                            .map_err(|_| InteractionRejection::Busy)
                    })
                    .map(|_| {
                        let (default, addons) = attachments(weapon);
                        let selected = if repeat {
                            loop {
                                let selected = addons[session.random() as usize % addons.len()];
                                if selected != previous {
                                    break selected;
                                }
                            }
                        } else {
                            default
                        };
                        (selected != "none").then(|| selected.to_string())
                    });
                match result {
                    Ok(attachment) => {
                        stations.attachment = attachment;
                        stations.deposited = if repeat { old_ammo } else { None };
                        inventory.cancel_action();
                        let seconds = definition
                            .content
                            .weapon_named("weapon.zombie_knuckle_crack")
                            .map_or(2.1, |d| d.mechanics.equip_seconds);
                        commands.entity(player_entity).insert(
                            crate::actions::HandReservation::timed(
                                crate::actions::HandAction::Station,
                                seconds,
                            ),
                        );
                        if inventory.active().is_none()
                            && let Some(fists) =
                                definition.content.weapon_named("weapon.zombie_fists_zm")
                        {
                            let _ = inventory.grant(fists);
                        }
                        crate::audio::emit(
                            &mut commands,
                            "zmb_perks_packa_upgrade",
                            crate::audio::SoundSource::attached(entity),
                        );
                        stations.upgrade = UpgradePhase::Processing {
                            owner: player_entity,
                            current: current.expect("validated Pack-a-Punch input").id.clone(),
                            weapon: weapon.clone(),
                            remaining: upgrade_seconds(definition.map),
                        };
                        stations.purchases += 1;
                        focus.accepted += 1;
                    }
                    Err(error) => focus.rejection = Some(error),
                }
            }
            UpgradePhase::Processing { .. } => focus.prompt = "Pack-a-Punch processing".into(),
            UpgradePhase::Ready {
                owner,
                weapon,
                remaining,
            } => {
                let Some(d) = definition.content.weapon(&weapon) else {
                    return;
                };
                focus.prompt = format!("Press {key} to collect {} [{remaining:.0}s]", d.name);
                if pressed && !take_busy && owner == player_entity && inventory.receive(d).is_ok() {
                    if let Some(snapshot) = stations.deposited.take() {
                        inventory.restore_received(d, &snapshot);
                    } else {
                        inventory.fill_received(d);
                    }
                    inventory.set_attachment(&d.id, stations.attachment.take());
                    stations.upgrade = UpgradePhase::Idle;
                    stations.collections += 1;
                    focus.accepted += 1;
                }
            }
        },
    }
}

#[test]
fn dead_air_custom_weapons_roll_and_pack_independently() {
    use crate::{
        equipment::{GrenadeInventory, TacticalInventory},
        life::PlayerLethalPolicy,
        test_support,
        weapons::dead_air::{CORONA, CUTLASS, HARPOON, MORSE, RELAY, RIPTIDE, SIREN, UNDERTOW},
    };
    use bevy::ecs::system::RunSystemOnce;

    let mut game = test_support::armed_game();
    crate::maps::dead_air::configure(&mut game);
    for (name, other, result) in [
        (RELAY, SIREN, "Nine Lives"),
        (SIREN, RELAY, "Last Broadcast"),
        (UNDERTOW, RELAY, "Maelstrom"),
        (RIPTIDE, CUTLASS, "Whitewater"),
        (CUTLASS, RIPTIDE, "Broadside"),
        (MORSE, HARPOON, "Mayday"),
        (HARPOON, MORSE, "Leviathan"),
        (CORONA, UNDERTOW, "Solar Flare"),
    ] {
        if !crate::weapons::dead_air::available(name) {
            assert!(game.content.weapon_named(name).is_none());
            continue;
        }
        let other = if crate::weapons::dead_air::available(other) {
            other
        } else {
            RELAY
        };
        let mut world = World::new();
        let mut inventory = WeaponInventory::default();
        let tactical = TacticalInventory::default();
        inventory
            .grant(game.content.weapon_named(other).unwrap())
            .unwrap();
        let candidates = box_candidates(&game, &inventory, &tactical, 1, false);
        assert!(candidates.iter().any(|(id, _)| id.0 == name));
        assert!(!candidates.iter().any(|(id, _)| id.0 == other));
        inventory
            .receive(game.content.weapon_named(name).unwrap())
            .unwrap();
        inventory.cancel_action();
        let frag = game.content.weapon_named("weapon.frag_grenade_zm").unwrap();
        let player = world
            .spawn((
                test_support::standing_player(1.8, 1.53),
                Transform::IDENTITY,
                Vitality::human(100, 100, 1, PlayerLethalPolicy::SoloOrLastEligiblePlayer).unwrap(),
                inventory,
                tactical,
                GrenadeInventory::new(frag.id.clone(), frag.throwable.as_ref().unwrap()),
                crate::mines::MineInventory::default(),
            ))
            .id();
        let site = world
            .spawn((
                Station::PackAPunch,
                game.stations.as_ref().unwrap().pack.pose(),
            ))
            .id();
        world.insert_resource(game);
        world.init_resource::<Time<Fixed>>();
        world.init_resource::<GameInput>();
        world.init_resource::<crate::input::ControlSettings>();
        world.init_resource::<crate::tablets::TabletProgress>();
        world.init_resource::<crate::powerups::PowerupEffects>();
        world.init_resource::<crate::generators::Generators>();
        world.init_resource::<crate::environment::digging::Digging>();
        world.init_resource::<InteractionFocus>();
        world.init_resource::<Stations>();
        world.init_resource::<Session>();
        world.resource_mut::<Session>().points = 5000;
        world.resource_mut::<InteractionFocus>().target = Some(site);
        world.resource_mut::<GameInput>().use_held = true;
        world.run_system_once(interact).unwrap();
        assert_eq!(world.resource::<Session>().points, 0);
        world.resource_mut::<GameInput>().use_held = false;
        world.run_system_once(interact).unwrap();
        world
            .resource_mut::<Time<Fixed>>()
            .advance_by(std::time::Duration::from_secs(4));
        world.run_system_once(tick).unwrap();
        world
            .entity_mut(player)
            .remove::<crate::actions::HandReservation>();
        world.resource_mut::<GameInput>().use_held = true;
        world.run_system_once(interact).unwrap();
        assert_eq!(world.resource::<Stations>().collections, 1);
        game = world.remove_resource::<GameDefinition>().unwrap();
        let inventory = world.get::<WeaponInventory>(player).unwrap();
        let upgraded = inventory.definition(&game.content.weapons).unwrap();
        assert_eq!(upgraded.name.split(" (").next(), Some(result));
        assert_eq!(
            Some(&upgraded.id),
            game.content.weapon_named(name).unwrap().upgraded.as_ref()
        );
        assert!(inventory.owned_ids().any(|id| id.0 == other));
    }
}
