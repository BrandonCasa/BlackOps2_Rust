use crate::{
    assets::GameDefinition, gameplay::SessionEntity, interactions::Usable, maps::MapId,
    origins::PerkId, player::Player, solo_revive::PerkInventory,
};
use avian3d::prelude::*;
use bevy::prelude::*;

#[derive(serde::Deserialize)]
struct MachineModel {
    bounds: [[f32; 3]; 2],
}

impl MachineModel {
    fn collider(self) -> Collider {
        let [low, high] = self
            .bounds
            .map(|[x, y, z]| Vec3::new(x, z, -y) * crate::assets::SOURCE_UNIT_METERS);
        let size = (high - low).abs();
        Collider::compound(vec![(
            (low + high) * 0.5,
            Quat::IDENTITY,
            Collider::cuboid(size.x, size.y, size.z),
        )])
    }
}

pub(crate) fn bind_machines(game: &mut GameDefinition, root: &std::path::Path) {
    for perk in &mut game.content.perks {
        let Some(presentation) = &perk.presentation else {
            continue;
        };
        let (_, name) = presentation
            .0
            .split_once('.')
            .expect("perk presentation name");
        if perk.off_presentation.is_none() {
            perk.off_presentation = Some(match name.strip_suffix("_on") {
                Some(off) => crate::origins::ContentId(format!("actor.{off}")),
                None => presentation.clone(),
            });
        }
        perk.machine_shape = if perk.collision.is_empty() {
            let path = root.join(format!("model_export/{name}.native_model"));
            Some(crate::origins::read::<MachineModel>(&path).collider())
        } else {
            crate::environment::brushes::compound(&perk.collision, &[])
        };
    }
}

fn light(map: MapId, perk: &PerkId) -> Option<&'static str> {
    match perk.0.as_str() {
        "perk.quick_revive" => Some("misc/fx_zombie_cola_revive_on"),
        _ if map == MapId::Origins => None,
        "perk.juggernog" => Some("misc/fx_zombie_cola_jugg_on"),
        "perk.double_tap" => Some("misc/fx_zombie_cola_dtap_on"),
        "perk.mule_kick" => Some("misc/fx_zombie_cola_arsenal_on"),
        "perk.stamin_up" => Some("maps/zombie/fx_zmb_cola_staminup_on"),
        _ => Some("misc/fx_zombie_cola_on"),
    }
}

#[derive(Component)]
pub(crate) struct PerkMachine {
    perk: PerkId,
    powered: Option<bool>,
    visual: Option<Entity>,
    sounds: Vec<Entity>,
    power_age: f32,
    expiry: Option<f32>,
    bump_inside: bool,
    bump_clock: f32,
    vibration: Option<Vibration>,
    paths_disconnected: bool,
}
impl PerkMachine {
    #[cfg(feature = "dev-tools")]
    pub(crate) fn online(&self) -> bool {
        self.powered == Some(true) && self.expiry.is_none()
    }

    pub(crate) fn new(perk: PerkId) -> Self {
        Self {
            perk,
            powered: None,
            visual: None,
            sounds: Vec::new(),
            power_age: 0.,
            expiry: None,
            bump_inside: false,
            bump_clock: 0.,
            vibration: None,
            paths_disconnected: false,
        }
    }
}

struct Vibration {
    age: f32,
    seconds: f32,
    period: f32,
    delta: Vec2,
}
impl Vibration {
    fn new(direction: Vec3, amplitude: f32, period: f32, seconds: f32, yaw: Quat) -> Self {
        let direction = direction.normalize_or_zero() * amplitude;
        Self {
            age: 0.,
            seconds,
            period,
            delta: Vec2::new(
                direction.dot(yaw * Vec3::X),
                -direction.dot(yaw * Vec3::NEG_Z),
            ),
        }
    }
    fn rotation(&self) -> Quat {
        if self.age >= self.seconds + self.period {
            return Quat::IDENTITY;
        }
        let phase = (std::f32::consts::TAU * (self.age - self.seconds) / self.period).sin();
        Quat::from_rotation_z((-self.delta.x * phase).to_radians())
            * Quat::from_rotation_x((self.delta.y * phase).to_radians())
    }
}

pub(super) fn update(
    mut commands: Commands,
    time: Res<Time>,
    game: Res<GameDefinition>,
    generators: Res<crate::generators::Generators>,
    power: Option<Res<crate::maps::Power>>,
    server: Res<AssetServer>,
    spatial: SpatialQuery,
    mut navigation: ResMut<crate::navigation::Navigation>,
    mut machines: Query<(
        Entity,
        Option<&Usable>,
        &Transform,
        &Collider,
        Option<&ColliderAabb>,
        Has<crate::movement::platforms::MovingPlatform>,
        &mut PerkMachine,
    )>,
    players: Query<
        (
            Entity,
            &Transform,
            &Collider,
            &crate::life::Vitality,
            &PerkInventory,
            &crate::access::TriggerClientMode,
        ),
        With<Player>,
    >,
    mut triggers: Query<
        (
            Entity,
            &crate::environment::triggers::MapTrigger,
            &Collider,
            &Transform,
            &mut crate::environment::triggers::TriggerState,
        ),
        Without<Player>,
    >,
) {
    let Some((owner, player_pose, player_shape, health, inventory, client_mode)) =
        players.iter().next()
    else {
        return;
    };
    for (entity, usable, pose, shape, bounds, moving, mut machine) in &mut machines {
        let Some(perk) = game
            .content
            .perks
            .iter()
            .find(|perk| perk.id == machine.perk)
        else {
            continue;
        };
        if !machine.paths_disconnected {
            if let Some(radius) = perk.path_bounds_radius {
                if bounds.is_some_and(|b| b.min.is_finite() && b.max.is_finite()) {
                    machine.paths_disconnected =
                        navigation.disconnect_paths(entity, pose.translation, radius, &spatial);
                }
            } else if !moving {
                // Model-only machines have no path radius. Sweep walker width
                // against the placed hull, leaving elevator routes dynamic.
                navigation.block_clips(entity, std::iter::once((pose, shape)));
                machine.paths_disconnected = true;
            }
        }
        let powered = perk
            .generator
            .as_ref()
            .is_none_or(|generator| generators.powered(generator))
            && power
                .as_ref()
                .is_none_or(|power| power.perk_online(&machine.perk, pose.translation));
        if machine.expiry.is_none()
            && machine.perk == game.solo_revive.perk
            && inventory.solo_purchases >= game.solo_revive.maximum_purchases
        {
            machine.expiry = Some(0.);
            commands.entity(entity).remove::<Usable>();
            if let Some(id) = usable.and_then(|u| u.source.source_trigger.as_ref()) {
                for (_, native, _, _, mut state) in &mut triggers {
                    if native.0 == *id {
                        state.enabled = false;
                    }
                }
            }
        }
        let exhausted = machine.expiry.is_some();
        if (!powered || exhausted) && !machine.sounds.is_empty() {
            for sound in machine.sounds.drain(..) {
                commands.entity(sound).try_despawn();
            }
        }
        if !exhausted && machine.powered != Some(powered) {
            if let Some(visual) = machine.visual.take() {
                commands.entity(visual).try_despawn();
            }
            machine.vibration = None;
            let presentation = if powered {
                perk.presentation.as_ref()
            } else {
                perk.off_presentation.as_ref()
            };
            if let Some(scene) = presentation
                .and_then(|id| {
                    game.content
                        .presentations
                        .iter()
                        .find(|presentation| presentation.id == *id)
                })
                .and_then(|presentation| presentation.scene.as_ref())
            {
                machine.visual = Some(
                    commands
                        .spawn((
                            SessionEntity,
                            ChildOf(entity),
                            WorldAssetRoot(server.load(scene.clone())),
                            Transform::default(),
                            Visibility::Inherited,
                        ))
                        .id(),
                );
            }
            if powered {
                machine.vibration = Some(Vibration::new(Vec3::Z, 0.3, 0.4, 3., pose.rotation));
                let source = crate::audio::SoundSource::attached(machine.visual.unwrap_or(entity));
                crate::audio::emit(&mut commands, "zmb_perks_power_on", source);
                machine.sounds.push(crate::audio::emit_loop(
                    &mut commands,
                    "zmb_perks_machine_loop",
                    source,
                ));
                if let Some(native) = super::music(&perk.id) {
                    machine.sounds.push(crate::audio::emit_loop(
                        &mut commands,
                        format!("mus_perks_{native}_jingle"),
                        source,
                    ));
                }
            }
            machine.powered = Some(powered);
            machine.power_age = 0.;
        }
        let previous_age = machine.power_age;
        machine.power_age += time.delta_secs();
        if powered
            && !exhausted
            && previous_age < 3.
            && machine.power_age >= 3.
            && let Some(visual) = machine.visual
            && let Some(effect) = light(game.map, &perk.id)
        {
            crate::native_fx::attach(&mut commands, effect, visual, Transform::default());
        }
        if let Some(previous) = machine.expiry {
            let elapsed = previous + time.delta_secs();
            machine.expiry = Some(elapsed);
            if previous < 2. && elapsed >= 2. {
                let mut direction = Vec2::new(-pose.translation.z, pose.translation.x);
                if direction.y < 0. || direction.x > 0. && direction.y > 0. {
                    direction.y = -direction.y;
                } else if direction.x < 0. {
                    direction.x = -direction.x;
                }
                machine.vibration = Some(Vibration::new(
                    Vec3::new(direction.x, 0., -direction.y),
                    10.,
                    0.5,
                    4.,
                    pose.rotation,
                ));
                crate::audio::emit(
                    &mut commands,
                    "zmb_box_move",
                    crate::audio::SoundSource::attached(machine.visual.unwrap_or(entity)),
                );
                crate::audio::emit(
                    &mut commands,
                    "zmb_whoosh",
                    crate::audio::SoundSource::World(pose.translation),
                );
            }
            if elapsed >= 5. {
                navigation.connect_paths(entity);
                crate::native_fx::emit(
                    &mut commands,
                    "misc/fx_zombie_couch_effect",
                    Transform::from_translation(pose.translation + Vec3::Y * (40. * 0.0254)),
                );
                crate::audio::emit(
                    &mut commands,
                    "zmb_box_poof",
                    crate::audio::SoundSource::World(pose.translation + Vec3::Y * (40. * 0.0254)),
                );
                if let Some(visual) = machine.visual.take() {
                    commands.entity(visual).try_despawn();
                }
                commands
                    .entity(entity)
                    .insert(ColliderDisabled)
                    .remove::<PerkMachine>();
                continue;
            }
        }
        if let Some(vibration) = machine.vibration.as_mut() {
            vibration.age += time.delta_secs();
        }
        if let Some(visual) = machine.visual
            && (machine.vibration.is_some() || machine.expiry.is_some())
        {
            commands.entity(visual).insert(
                Transform::from_xyz(
                    0.,
                    machine.expiry.map_or(0., |elapsed| {
                        40. * 0.0254 * ((elapsed - 2.) / 3.).clamp(0., 1.)
                    }),
                    0.,
                )
                .with_rotation(
                    machine
                        .vibration
                        .as_ref()
                        .map_or(Quat::IDENTITY, Vibration::rotation),
                ),
            );
        }
        if machine
            .vibration
            .as_ref()
            .is_some_and(|v| v.age >= v.seconds + v.period)
        {
            machine.vibration = None;
        }
        machine.bump_clock -= time.delta_secs();
        if machine.bump_clock <= 0.
            && let Some(bump) = &perk.bump_trigger
        {
            let inside = triggers
                .iter()
                .find(|(_, native, _, _, _)| native.0 == *bump)
                .is_some_and(|(trigger, _, _, _, state)| {
                    let actor = crate::environment::triggers::TriggerActor {
                        contact_mask: 0x200000,
                        ..default()
                    };
                    state.accepts_actor(&actor, Some(client_mode.0))
                        && spatial
                            .shape_intersections(
                                player_shape,
                                player_pose.translation,
                                player_pose.rotation,
                                &SpatialQueryFilter::from_mask(
                                    crate::environment::triggers::TRIGGER_LAYER,
                                ),
                            )
                            .contains(&trigger)
                });
            if inside && !machine.bump_inside {
                crate::audio::emit(
                    &mut commands,
                    "zmb_perks_bump_bottle",
                    crate::audio::SoundSource::attached(owner),
                );
            }
            machine.bump_inside = inside && health.state() == crate::life::LifeState::Standing;
            machine.bump_clock = if machine.bump_inside { 0.5 } else { 0. };
        }
    }
}

#[test]
fn machine_collision_respects_the_offset_and_axes_of_the_model() {
    let shape = MachineModel {
        bounds: [[-26., -24., 0.], [22., 12., 86.]],
    }
    .collider();
    let bounds = shape.aabb(Vec3::ZERO, Quat::IDENTITY, 0.);
    let inch = crate::assets::SOURCE_UNIT_METERS;
    assert!(
        bounds
            .min
            .abs_diff_eq(Vec3::new(-26., 0., -12.) * inch, 1e-5)
    );
    assert!(
        bounds
            .max
            .abs_diff_eq(Vec3::new(22., 86., 24.) * inch, 1e-5)
    );
}
