use super::movers::ScriptAnimation;
use super::*;
use crate::{
    access::ZoneAccess,
    audio::{self, SoundSource},
    damage::{DamageQueue, Impact, ImpactSource},
    environment::{
        brushes::MapBrush,
        support::{EnvironmentOwner, EnvironmentalHit, ShootableEnvironment},
    },
    gameplay::{Session, Zombie},
    native_fx::{self, Exploders},
    origins::DamageCategory,
    player::Player,
    weapons::HitRegion,
};
use avian3d::prelude::{Collider, ColliderDisabled, CollisionLayers, LayerMask, Sensor};

mod achievements;
mod avogadro;
mod bus;
mod dialogue;
mod doors;
mod fog;
mod inert;
mod jet;
mod tower;
mod world;

pub(crate) use jet::Jet;
pub(crate) use world::{ReactorGrade, WorldState as Lava};

#[derive(Component)]
pub(crate) struct DenizenAttack {
    pub scratch: u8,
    pub flash: f32,
    pub progress: u8,
}

#[derive(Component)]
pub(crate) struct Electrified(pub f32);

#[derive(Component)]
pub(crate) struct LavaBurn(pub f32);

#[derive(Component)]
pub(crate) struct Blackout(pub f32);

#[derive(Component)]
pub(crate) struct DenizenHint(pub f32);

#[derive(Component)]
pub(crate) struct DenizenHands {
    pub action: crate::origins::content::WeaponAnimation,
    pub timing: Option<(f32, f32)>,
}

#[derive(Component)]
pub(crate) struct BoardingBus;

pub(super) struct Plugin;
impl bevy::app::Plugin for Plugin {
    fn build(&self, app: &mut App) {
        if app.world().resource::<MapId>() != &MapId::TranZit {
            return;
        }
        achievements::install(app);
        avogadro::install(app);
        bus::install(app);
        dialogue::install(app);
        doors::install(app);
        fog::install(app);
        inert::install(app);
        jet::install(app);
        tower::install(app);
        world::install(app);
    }
}

fn inches(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3::new(x, z, -y) * INCH
}
fn local(pose: &Transform, point: Vec3) -> Vec3 {
    pose.rotation.inverse() * (point - pose.translation)
}
fn native_angles(text: &str) -> Quat {
    let mut values = text
        .split_whitespace()
        .map(|s| s.parse::<f32>().unwrap().to_radians());
    let pitch = values.next().unwrap_or_default();
    let yaw = values.next().unwrap_or_default();
    let roll = values.next().unwrap_or_default();
    Quat::from_rotation_y(yaw) * Quat::from_rotation_z(-pitch) * Quat::from_rotation_x(roll)
}

#[derive(Clone)]
struct Volume {
    shape: Collider,
    pose: Transform,
}
impl Volume {
    fn new(site: &Site) -> Self {
        Self {
            shape: site.collider.clone().unwrap_or_else(|| {
                panic!(
                    "missing {} ({}) collider",
                    site.get("targetname"),
                    site.model()
                )
            }),
            pose: site.pose,
        }
    }
    fn touches(&self, pose: &Transform, body: &Collider) -> bool {
        avian3d::collision::collider::contact_query::intersection_test(
            &self.shape,
            self.pose.translation,
            self.pose.rotation,
            body,
            pose.translation,
            pose.rotation,
        )
        .unwrap_or(false)
    }
    fn contains(&self, point: Vec3) -> bool {
        self.shape
            .contains_point(self.pose.translation, self.pose.rotation, point)
    }
}
fn volumes(game: &GameDefinition, name: &str) -> Vec<Volume> {
    game.sites
        .iter()
        .filter(|s| s.named(name) && s.collider.is_some())
        .map(Volume::new)
        .collect()
}
fn in_any(volumes: &[Volume], point: Vec3) -> bool {
    volumes.iter().any(|v| v.contains(point))
}
fn blast_target() -> impl Bundle {
    use crate::environment::{support::DamageTriggerState, triggers::TriggerState};
    let trigger = TriggerState {
        enabled: true,
        contents: 0,
        spawnflags: 0,
        excluded_clients: default(),
        team: None,
        team_inverted: false,
        automatic: false,
        touch_callback: false,
        look_at: false,
        delete_on_activation: false,
    };
    let mut damage = DamageTriggerState::default();
    damage.brush = true;
    (trigger, damage)
}
fn shootable(collider: Collider, owner: EnvironmentOwner) -> impl Bundle {
    (
        collider,
        Sensor,
        CollisionLayers::new(16u32, LayerMask::NONE),
        owner,
        ShootableEnvironment,
    )
}
fn impact(
    queue: &mut DamageQueue,
    attacker: Entity,
    target: Entity,
    point: Vec3,
    source: ImpactSource,
    category: DamageCategory,
    amount: u32,
) {
    queue.0.push(Impact {
        attacker,
        target,
        point: Some(point),
        source,
        category,
        amount,
        region: HitRegion::None,
    });
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &mut World, result: &mut serde_json::Value) {
    let data = &mut result["tranzit"];
    *data = serde_json::json!({});
    achievements::inspect(world, data);
    avogadro::inspect(world, data);
    bus::inspect(world, data);
    doors::inspect(world, data);
    fog::inspect(world, data);
    inert::inspect(world, data);
    jet::inspect(world, data);
    tower::inspect(world, data);
    world::inspect(world, data);
}
