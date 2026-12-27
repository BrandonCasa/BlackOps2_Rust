//! Buried's level scripts share native target links, movers and damage triggers.
//! World brushes outlive the session, so changes must also survive save/restore.
use super::{
    motion::Motion,
    movers::{ScriptAnimation, platform},
    *,
};
use crate::{
    access::ZoneAccess,
    environment::{
        brushes::MapBrush,
        support::{DamageTriggerState, EnvironmentalHit},
        triggers::TriggerState,
    },
    gameplay::Session,
    native_fx::{self, Exploders},
    player::Player,
    weapons::WeaponInventory,
};
use avian3d::{
    collision::collider::contact_query,
    prelude::{Collider, ColliderDisabled, CollisionLayers, Sensor},
};
use std::collections::BTreeMap;

mod awards;
mod ghosts;
pub(crate) use ghosts::spawn_ghost;
mod layout;
mod paralyzer;
mod quest;
mod sloth;
pub(crate) use sloth::summon_sloth;
mod time_bomb;
mod town;
mod vulture;
#[derive(Resource, Default)]
pub(crate) struct BuriedVision {
    pub time_bomb: f32,
    pub saved_round: Option<u32>,
    pub device: Option<Vec3>,
    pub noir: bool,
    pub flash: f32,
    pub maxis: bool,
    pub heat: f32,
    pub overheated: bool,
    pub stink: f32,
    pub ghost_lights: bool,
}

// Scr_SightTracePassed (0x645b80) switches the trace mask
// with its third parameter. Trigger volumes never count as opaque scenery.
#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct Sight<'w, 's> {
    sensors: crate::environment::SceneSensors<'w, 's>,
    world: Query<'w, 's, &'static crate::assets::WorldContents>,
    actors: Query<'w, 's, Entity, With<crate::gameplay::Zombie>>,
    rigs: Query<'w, 's, &'static crate::enemies::ActorRig>,
    bones: Query<'w, 's, &'static GlobalTransform>,
}

impl Sight<'_, '_> {
    fn spine(&self, actor: Entity, fallback: Vec3) -> Vec3 {
        self.rigs
            .iter()
            .find_map(|rig| rig.joint(actor, "j_spinelower"))
            .and_then(|e| self.bones.get(e).ok())
            .map(|t| t.translation())
            .filter(|p| p.distance_squared(fallback) < 4.)
            .unwrap_or(fallback)
    }

    fn blocked(
        &self,
        spatial: &avian3d::prelude::SpatialQuery,
        start: Vec3,
        end: Vec3,
        ignore: impl IntoIterator<Item = Entity>,
        bodies: bool,
    ) -> bool {
        let delta = end - start;
        let Ok(dir) = Dir3::new(delta) else {
            return false;
        };
        let mask = if bodies { 0x02809803 } else { 0x00801803 };
        spatial
            .cast_ray_predicate(
                start,
                dir,
                delta.length(),
                false,
                &crate::environment::solids(ignore),
                &|e| {
                    !self.sensors.contains(e)
                        && (bodies || !self.actors.contains(e))
                        && !self.world.get(e).is_ok_and(|value| value.0 & mask == 0)
                },
            )
            .is_some()
    }
}

#[derive(Resource, Default)]
struct Locks {
    rewind: bool,
    ghosts: bool,
}

fn suspend(locks: Res<Locks>, mut paused: ResMut<SuspendRounds>) {
    if locks.is_changed() {
        paused.0 = locks.rewind || locks.ghosts;
    }
}

pub(super) struct Plugin;

impl bevy::app::Plugin for Plugin {
    fn build(&self, app: &mut App) {
        if app.world().get_resource::<MapId>() != Some(&MapId::Buried) {
            return;
        }
        app.init_resource::<Brushes>()
            .init_resource::<BuriedVision>()
            .init_resource::<Locks>()
            .add_systems(
                OnEnter(GameState::StartingSession),
                (
                    crate::session::reset::<BuriedVision>,
                    crate::session::reset::<Locks>,
                )
                    .in_set(SessionSetup::Prepare),
            )
            .add_systems(
                FixedUpdate,
                suspend
                    .after(GameStep::Zombies)
                    .before(GameStep::Rounds)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                OnEnter(GameState::StartingSession),
                bind_brushes.in_set(SessionSetup::Prepare),
            )
            .add_systems(crate::session::SessionTeardown, restore_brushes)
            .add_plugins((
                awards::Plugin,
                vulture::Plugin,
                layout::Plugin,
                ghosts::Plugin,
                town::Plugin,
                sloth::Plugin,
                paralyzer::Plugin,
                time_bomb::Plugin,
                quest::Plugin,
            ));
    }
}

fn sites<'a>(game: &'a GameDefinition, name: &'a str) -> impl Iterator<Item = &'a Site> {
    game.sites.iter().filter(move |s| s.named(name))
}

fn forward(player: &Player) -> Vec3 {
    Quat::from_euler(EulerRot::YXZ, player.yaw, player.pitch, 0.) * Vec3::NEG_Z
}

fn feet(player: &Player, pose: &Transform) -> Vec3 {
    pose.translation - Vec3::Y * player.height * 0.5
}

fn vector(site: &Site, key: &str) -> Vec3 {
    let mut source = site
        .get(key)
        .split_whitespace()
        .map(|s| s.parse::<f32>().expect("native coordinate"));
    let (x, y, z) = (
        source.next().unwrap(),
        source.next().unwrap(),
        source.next().unwrap(),
    );
    Vec3::new(x, z, -y) * INCH
}

#[derive(Clone)]
struct Volume {
    pose: Transform,
    shape: Collider,
}

impl Volume {
    fn new(site: &Site) -> Self {
        Self {
            pose: site.pose,
            shape: site.collider.clone().unwrap_or_else(|| {
                panic!(
                    "Missing Buried brush {} ({})",
                    site.id,
                    site.get("targetname")
                )
            }),
        }
    }
    fn touches(&self, pose: &Transform, shape: &Collider) -> bool {
        contact_query::intersection_test(
            &self.shape,
            self.pose.translation,
            self.pose.rotation,
            shape,
            pose.translation,
            pose.rotation,
        )
        .unwrap_or(false)
    }
}

fn damage_volume(site: &Site) -> impl Bundle {
    damage_shape(site.pose, Volume::new(site).shape, site)
}

fn damage_shape(pose: Transform, shape: Collider, site: &Site) -> impl Bundle {
    // A script's damage thread receives each hit, before the accumulated
    // trigger notifies its targets. The fountain and boards use this path.
    (
        SessionEntity,
        pose,
        shape,
        Sensor,
        CollisionLayers::NONE,
        TriggerState {
            enabled: true,
            contents: 0x405c0008,
            spawnflags: site.get("spawnflags").parse::<u32>().unwrap_or(0) & !0x40,
            excluded_clients: default(),
            team: None,
            team_inverted: false,
            automatic: false,
            touch_callback: false,
            look_at: false,
            delete_on_activation: false,
        },
        DamageTriggerState::from_source(&site.fields),
    )
}

struct Brush {
    root: Entity,
    colliders: Vec<Entity>,
    initial: Visibility,
    origin: Transform,
    changed: bool,
}

#[derive(Resource, Default)]
struct Brushes(BTreeMap<String, Vec<Brush>>);

fn bind_brushes(
    mut index: ResMut<Brushes>,
    game: Res<GameDefinition>,
    roots: Query<(
        Entity,
        &MapBrush,
        &Transform,
        Option<&Visibility>,
        Option<&Children>,
    )>,
    solid: Query<(), With<crate::assets::WorldContents>>,
) {
    let names: BTreeMap<_, _> = game
        .sites
        .iter()
        .map(|site| (site.id, site.get("targetname")))
        .collect();
    index.0.clear();
    for (root, brush, pose, visibility, children) in &roots {
        let Some(id) = brush
            .id
            .strip_prefix("brush.native.")
            .and_then(|s| s.parse::<u32>().ok())
        else {
            continue;
        };
        let Some(&name) = names.get(&id) else {
            continue;
        };
        if name.is_empty() {
            continue;
        }
        let colliders = children
            .into_iter()
            .flat_map(|c| c.iter())
            .filter(|e| solid.contains(*e))
            .collect();
        index.0.entry(name.to_owned()).or_default().push(Brush {
            root,
            colliders,
            initial: visibility.copied().unwrap_or_default(),
            origin: *pose,
            changed: false,
        });
    }
}

impl Brushes {
    fn show(&mut self, commands: &mut Commands, name: &str, visible: bool, solid: bool) {
        if let Some(group) = self.0.get_mut(name) {
            for brush in group {
                brush.changed = true;
                commands.entity(brush.root).insert(if visible {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                });
                for e in &brush.colliders {
                    if solid {
                        commands.entity(*e).remove::<ColliderDisabled>();
                    } else {
                        commands.entity(*e).insert(ColliderDisabled);
                    }
                }
            }
        }
    }
    fn remove(&mut self, commands: &mut Commands, name: &str) {
        self.show(commands, name, false, false)
    }
    fn shift(&mut self, commands: &mut Commands, name: &str, offset: Vec3) {
        if let Some(group) = self.0.get_mut(name) {
            for brush in group {
                brush.changed = true;
                commands.entity(brush.root).insert(
                    brush
                        .origin
                        .with_translation(brush.origin.translation + offset),
                );
            }
        }
    }
}

fn restore_brushes(mut commands: Commands, mut index: ResMut<Brushes>) {
    for brush in index.0.values().flatten().filter(|b| b.changed) {
        if let Ok(mut root) = commands.get_entity(brush.root) {
            root.insert((brush.initial, brush.origin));
        }
        for e in &brush.colliders {
            if let Ok(mut e) = commands.get_entity(*e) {
                e.remove::<ColliderDisabled>();
            }
        }
    }
    index.0.clear();
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &mut World, result: &mut serde_json::Value) {
    let mut state = serde_json::json!({});
    layout::inspect(world, &mut state);
    vulture::inspect(world, &mut state);
    ghosts::inspect(world, &mut state);
    town::inspect(world, &mut state);
    sloth::inspect(world, &mut state);
    paralyzer::inspect(world, &mut state);
    time_bomb::inspect(world, &mut state);
    quest::inspect(world, &mut state);
    result["buried"] = state;
}
