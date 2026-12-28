mod markers;
mod particles;

use super::{
    CombatCamera, CombatSet, LocalPlayer, Soldier,
    equipment::{Device, Item, Projectile},
    health,
    streaks::Streak,
};
use crate::{
    life::Vitality,
    movement::MotionFeedback,
    multiplayer::{
        LevelReady, MatchConfig, arsenal::Models, menu::InputBlocked, network::Client,
        rules::MatchRules,
    },
    player::{Player, PreviousEye},
    rendering::{GameCamera, display::GameUiCamera},
    weapons::WeaponInventory,
};
use avian3d::prelude::SpatialQuery;
use bevy::{
    prelude::*,
    world_serialization::{WorldAsset, WorldAssetRoot},
};
use bevy_pbr::MeshMaterial3d;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Message, Serialize, Deserialize)]
pub(super) enum Effect {
    Shot {
        owner: u32,
        left: bool,
        origin: Vec3,
        end: Vec3,
        flash: bool,
    },
    Tracer {
        origin: Vec3,
        end: Vec3,
    },
    Spark {
        position: Vec3,
        normal: Vec3,
    },
    Blood {
        position: Vec3,
        direction: Vec3,
    },
    Explosion {
        position: Vec3,
        radius: f32,
    },
}

#[derive(Clone, Copy, Serialize, Deserialize)]
pub(super) struct Prop {
    pub id: u64,
    pub kind: Item,
    pub streak: Option<Streak>,
    pub in_flight: bool,
    pub age: f32,
    pub loot: Option<usize>,
    pub owner: u32,
    pub position: Vec3,
    pub direction: Vec3,
}

impl Prop {
    fn model(self, models: &Models) -> Option<&str> {
        if let Some(streak) = self.streak {
            return models.streak(streak.id());
        }
        if self.kind == Item::Kit {
            if let Some(index) = self.loot
                && let Some(gun) = crate::multiplayer::arsenal::catalog().weapons.get(index)
                && let Some(path) = models.world(&gun.id)
            {
                return Some(path);
            }
            return models
                .objective("p_glo_scavenger_pack_obj")
                .or_else(|| models.objective("p_glo_scavenger_pack"));
        }
        let weapon = self.kind.model_id()?;
        if self.in_flight || matches!(self.kind, Item::Blade | Item::Axe) {
            models.projectile(weapon).or_else(|| models.world(weapon))
        } else {
            models.world(weapon).or_else(|| models.projectile(weapon))
        }
    }

    fn transform(self, scale: Vec3) -> Transform {
        let mut forward = self.direction;
        if !self.in_flight && !self.kind.airborne() {
            forward.y = 0.;
        }
        let yaw = (-forward.z).atan2(forward.x);
        let pitch = forward.y.atan2(forward.xz().length());
        let spin = if self.in_flight && self.kind == Item::Axe {
            -self.age * 24.
        } else {
            0.
        };
        Transform {
            translation: self.position,
            rotation: Quat::from_rotation_y(yaw) * Quat::from_rotation_z(pitch + spin),
            scale,
        }
    }
}

#[derive(Resource, Default)]
pub(super) struct ReplicaProps(pub Vec<Prop>);

#[derive(Component)]
struct Visual {
    id: u64,
    scale: Vec3,
}

#[derive(Component)]
struct Flash;

pub(super) fn install(app: &mut App) {
    app.add_systems(PostStartup, setup.after(crate::rendering::setup))
        .add_systems(
            Update,
            (
                follow,
                (
                    collect_props.run_if(not(resource_exists::<Client>)),
                    display_props,
                )
                    .chain(),
            )
                .in_set(CombatSet::Presentation)
                .run_if(resource_exists::<LevelReady>),
        );
    particles::install(app);
    markers::install(app);
}

fn setup(
    mut commands: Commands,
    view: Query<Entity, With<GameCamera>>,
    ui: Query<Entity, With<GameUiCamera>>,
) {
    if let Ok(entity) = view.single() {
        commands
            .entity(entity)
            .insert((CombatCamera, Name::new("Multiplayer view")));
    }
    if let Ok(entity) = ui.single() {
        commands.entity(entity).insert(IsDefaultUiCamera);
    }
    commands.spawn((
        Flash,
        GlobalZIndex(200),
        Pickable::IGNORE,
        BackgroundColor(Color::NONE),
        Node {
            position_type: PositionType::Absolute,
            width: percent(100.),
            height: percent(100.),
            ..default()
        },
    ));
}

fn vertical_fov(horizontal: f32, aspect: f32) -> f32 {
    2. * ((horizontal.to_radians() * 0.5).tan() / aspect.max(0.01)).atan()
}

fn follow(
    clock: Res<Time>,
    time: Res<Time<Fixed>>,
    config: Res<MatchConfig>,
    rules: Res<MatchRules>,
    blocked: Option<Res<InputBlocked>>,
    mut camera: Query<(&mut Transform, &mut Projection), With<CombatCamera>>,
    actors: Query<
        (
            &Player,
            &Transform,
            &PreviousEye,
            &WeaponInventory,
            &MotionFeedback,
            &Soldier,
            &Vitality,
            Has<LocalPlayer>,
        ),
        Without<CombatCamera>,
    >,
    mut curtain: Query<&mut BackgroundColor, With<Flash>>,
    mut effects: MessageReader<Effect>,
    mut shake: Local<f32>,
    query: SpatialQuery,
) {
    let Ok((mut view, mut projection)) = camera.single_mut() else {
        return;
    };
    let Some(local) = actors.iter().find(|actor| actor.7) else {
        return;
    };
    let alive = health(local.6) > 0;
    let owner = local.5;
    if let Ok(mut overlay) = curtain.single_mut() {
        let alpha = if alive && !blocked.is_some_and(|menu| menu.0) {
            (owner.status.flash * 1.15).clamp(0., 1.)
        } else {
            0.
        };
        overlay.set_if_neq(BackgroundColor(Color::srgba(1., 1., 1., alpha)));
    }
    let watched = if alive {
        None
    } else {
        let killer = owner
            .killer
            .filter(|_| !rules.settings.hardcore && owner.respawn > 0.);
        actors
            .iter()
            .find(|actor| health(actor.6) > 0 && Some(actor.5.id) == killer)
            .or_else(|| {
                actors.iter().find(|actor| {
                    health(actor.6) > 0 && (!rules.mode.team_based() || actor.5.team == owner.team)
                })
            })
    };
    let (player, body, previous, inventory, feedback, soldier, _, _) = watched.unwrap_or(local);
    let fraction = time.overstep_fraction();
    let base = previous.0.lerp(player.eye(body), fraction);
    let (offset, mut angles) = feedback.camera(player, fraction);
    *shake = (*shake - clock.delta_secs() * 7.).max(0.);
    for event in effects.read() {
        if let Effect::Explosion { position, radius } = event {
            let weight = (1. - base.distance(*position) / (2.7 * radius.max(1.))).max(0.);
            *shake = shake.max(weight * 2.4);
        }
    }
    let now = clock.elapsed_secs();
    angles += Vec3::new((now * 75.).sin(), (now * 92.).cos(), (now * 53.).cos()) * *shake;
    if soldier.status.concussion > 0. {
        angles.z += (now * 5.).sin() * soldier.status.concussion.min(2.5);
    }
    let mut rotation = MotionFeedback::rotation(player, angles);
    let mut translation = base + offset;
    let remote = owner.status.remote.filter(|_| alive);
    if let Some(driver) = remote {
        translation = driver.position;
        rotation = driver.rotation(player);
    } else if watched.is_some() {
        let behind = rotation * Vec3::new(0.32, 0.28, 1.);
        let dir = Dir3::new(behind).unwrap_or(Dir3::Z);
        let distance = query
            .cast_ray(
                base,
                dir,
                behind.length(),
                true,
                &crate::environment::solids([]),
            )
            .map_or(behind.length(), |hit| (hit.distance - 0.16).max(0.));
        translation += *dir * distance;
    } else if !alive {
        translation.y = body.translation.y - player.height * 0.5 + 0.35;
    }
    view.set_if_neq(Transform {
        translation,
        rotation,
        ..*view
    });
    if let Projection::Perspective(lens) = &mut *projection {
        let hip = vertical_fov(config.fov, lens.aspect_ratio);
        lens.fov = if remote.is_some() || !alive {
            hip
        } else {
            inventory
                .definition(&soldier.weapons)
                .map_or(hip, |weapon| inventory.ads_fov(hip.to_degrees(), weapon))
        };
    }
}

fn collect_props(
    mut props: ResMut<ReplicaProps>,
    devices: Query<(Entity, &Device)>,
    projectiles: Query<(Entity, &Projectile)>,
) {
    props.0.clear();
    props
        .0
        .extend(devices.iter().map(|(entity, device)| device.prop(entity)));
    props
        .0
        .extend(projectiles.iter().map(|(entity, shot)| shot.prop(entity)));
}

fn display_props(
    mut commands: Commands,
    models: Option<Res<Models>>,
    server: Res<AssetServer>,
    palette: Res<particles::Palette>,
    props: Res<ReplicaProps>,
    local: Query<&Soldier, With<LocalPlayer>>,
    mut visuals: Query<(Entity, &Visual, &mut Transform)>,
    mut cache: Local<HashMap<String, Handle<WorldAsset>>>,
    mut visible: Local<HashMap<u64, Prop>>,
) {
    let active = local
        .single()
        .ok()
        .and_then(|actor| actor.status.remote)
        .map(|camera| camera.prop);
    visible.clear();
    visible.extend(
        props
            .0
            .iter()
            .filter(|prop| Some(prop.id) != active)
            .map(|prop| (prop.id, *prop)),
    );
    for (entity, visual, mut pose) in &mut visuals {
        if let Some(item) = visible.remove(&visual.id) {
            pose.set_if_neq(item.transform(visual.scale));
        } else {
            commands.entity(entity).despawn();
        }
    }
    for &item in visible.values() {
        if let Some(path) = models.as_deref().and_then(|models| item.model(models)) {
            let handle = if let Some(handle) = cache.get(path) {
                handle.clone()
            } else {
                let handle = server.load::<WorldAsset>(path.to_owned());
                cache.insert(path.to_owned(), handle.clone());
                handle
            };
            let scale = Vec3::splat(crate::assets::SOURCE_UNIT_METERS);
            commands.spawn((
                Visual { id: item.id, scale },
                item.transform(scale),
                WorldAssetRoot(handle),
                Visibility::Inherited,
            ));
        } else {
            let scale = match item.kind {
                Item::Kit | Item::Trophy | Item::Car => Vec3::new(0.36, 0.16, 0.21),
                Item::Helicopter | Item::Jet => Vec3::new(5., 1.2, 2.3),
                Item::Drone => Vec3::new(0.55, 0.12, 0.45),
                Item::Sentry | Item::Guardian | Item::Tank | Item::Dog | Item::CarePackage => {
                    Vec3::new(0.78, 0.64, 0.5)
                }
                Item::Axe | Item::Bolt | Item::Rocket | Item::Blade => {
                    Vec3::new(0.28, 0.046, 0.046)
                }
                _ => Vec3::new(0.108, 0.072, 0.078),
            };
            commands.spawn((
                Visual { id: item.id, scale },
                item.transform(scale),
                Mesh3d(palette.cube.clone()),
                MeshMaterial3d(palette.steel.clone()),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn configured_horizontal_view_is_preserved_on_wide_screens() {
        for aspect in [4. / 3., 16. / 9., 21. / 9.] {
            let vertical = vertical_fov(90., aspect);
            let restored = 2. * ((vertical * 0.5).tan() * aspect).atan();
            assert!((restored.to_degrees() - 90.).abs() < 0.0001);
        }
    }
}
