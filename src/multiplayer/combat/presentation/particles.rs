use super::{CombatCamera, CombatSet, Effect, Item, ReplicaProps};
use crate::{
    multiplayer::combat::{LocalPlayer, Muzzle, Soldier},
    multiplayer::scene::{Effect as EffectMaterial, EffectPass},
    weapons::{WeaponInventory, sample},
};
use bevy::{
    asset::RenderAssetUsages,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use bevy_pbr::{MeshMaterial3d, StandardMaterial};
mod muzzle;
mod trails;

pub(super) fn install(app: &mut App) {
    app.add_systems(Startup, prepare)
        .add_systems(
            Update,
            (tick, trails::advance, muzzle::advance).after(CombatSet::Presentation),
        )
        .add_systems(
            PostUpdate,
            emit.after(crate::animation::AnimationPoseModifiers)
                .before(bevy::transform::TransformSystems::Propagate),
        );
    #[cfg(feature = "dev-tools")]
    app.init_resource::<trails::Journal>();
}

#[cfg(feature = "dev-tools")]
pub(in crate::multiplayer) fn inspect(world: &mut World) -> serde_json::Value {
    let mut state = trails::inspect(world);
    state["flashes"] = muzzle::inspect(world);
    state
}

#[derive(Resource)]
pub(super) struct Palette {
    pub cube: Handle<Mesh>,
    pub steel: Handle<EffectMaterial>,
    card: Handle<Mesh>,
    muzzle: muzzle::Plume,
    tracer: Handle<EffectMaterial>,
    vapor: Handle<EffectMaterial>,
    blood: Handle<EffectMaterial>,
    flame: Handle<EffectMaterial>,
    dust: Handle<EffectMaterial>,
    smoke: Handle<EffectMaterial>,
}

#[derive(Component)]
struct Particle {
    velocity: Vec3,
    gravity: f32,
    spin: f32,
    scale: Vec3,
    age: f32,
    duration: f32,
}

fn mask() -> Image {
    const SIZE: u32 = 64;
    let mut rgba = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let p = (Vec2::new(x as f32, y as f32) + 0.5) / (SIZE as f32 * 0.5) - 1.;
            let noise = ((p.x * 11. + (p.y * 9.).cos() * 2.).sin() * (p.y * 8.).cos()
                + (p.y * 26. + p.x * 13.).sin() * (p.x * 25.).cos() * 0.5)
                * 0.15;
            let alpha = ((1. - p.length_squared()).max(0.).powi(2) * (0.84 + noise)).min(1.);
            rgba.extend([255, 255, 255, (alpha * 255.) as u8]);
        }
    }
    Image::new(
        Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        rgba,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

fn prepare(
    mut commands: Commands,
    mut materials: ResMut<Assets<EffectMaterial>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
) {
    let muzzle = muzzle::prepare(&mut meshes, &mut images, &mut materials);
    let soft = images.add(mask());
    let mut material = |color, texture: bool, blend| {
        materials.add(EffectMaterial {
            base: StandardMaterial {
                base_color: color,
                base_color_texture: texture.then(|| soft.clone()),
                alpha_mode: blend,
                unlit: true,
                cull_mode: None,
                ..default()
            },
            extension: EffectPass {},
        })
    };
    commands.insert_resource(Palette {
        muzzle,
        cube: meshes.add(Cuboid::default()),
        card: meshes.add(Rectangle::default()),
        steel: material(Color::srgb(0.14, 0.18, 0.14), false, AlphaMode::Blend),
        tracer: material(
            Color::linear_rgba(2.6, 1.3, 0.45, 0.58),
            true,
            AlphaMode::Add,
        ),
        vapor: material(Color::srgba(0.86, 0.86, 0.86, 0.22), true, AlphaMode::Blend),
        blood: material(
            Color::srgba(0.43, 0.025, 0.016, 0.88),
            true,
            AlphaMode::Blend,
        ),
        flame: material(Color::linear_rgba(6., 1.5, 0.2, 0.8), true, AlphaMode::Add),
        dust: material(Color::srgba(0.3, 0.27, 0.23, 0.58), true, AlphaMode::Blend),
        smoke: material(Color::srgba(0.55, 0.56, 0.57, 0.84), true, AlphaMode::Blend),
    });
}

fn tick(
    mut commands: Commands,
    camera: Query<&Transform, With<CombatCamera>>,
    mut particles: Query<(Entity, &mut Transform, &mut Particle), Without<CombatCamera>>,
    clock: Res<Time>,
    #[cfg(feature = "dev-tools")] mut previous: Local<Option<std::time::Duration>>,
) {
    let Ok(view) = camera.single() else { return };
    #[cfg(feature = "dev-tools")]
    let dt = crate::multiplayer::arsenal::sample_delta(&clock, &mut previous);
    #[cfg(not(feature = "dev-tools"))]
    let dt = clock.delta_secs();
    for (entity, mut transform, mut particle) in &mut particles {
        particle.age += dt;
        if particle.age >= particle.duration {
            commands.entity(entity).despawn();
            continue;
        }
        let t = particle.age / particle.duration;
        transform.translation += particle.velocity * dt;
        particle.velocity.y -= particle.gravity * dt;
        transform.rotation = view.rotation * Quat::from_rotation_z(particle.spin * (0.3 + t));
        transform.scale = particle.scale * (0.4 + 0.6 * t) * ((1. - t) * 4.).min(1.);
    }
}

fn emit(
    mut commands: Commands,
    mut events: MessageReader<Effect>,
    camera: Query<&Transform, With<CombatCamera>>,
    sockets: Query<(Entity, &Muzzle)>,
    poses: bevy::transform::helper::TransformHelper,
    actors: Query<(Entity, &Soldier, &WeaponInventory, Has<LocalPlayer>)>,
    palette: Res<Palette>,
    clock: Res<Time>,
    props: Res<ReplicaProps>,
    mut seed: Local<u64>,
    mut smoke_step: Local<f32>,
    mut cadence: Local<trails::Cadence>,
    #[cfg(feature = "dev-tools")] mut journal: ResMut<trails::Journal>,
) {
    let Ok(view) = camera.single() else {
        return;
    };
    let mut count = 0;
    let mut random = || {
        *seed = seed.wrapping_add(1);
        sample(*seed) * 2. - 1.
    };
    let debris = |commands: &mut Commands,
                  position: Vec3,
                  velocity: Vec3,
                  duration: f32,
                  scale: f32,
                  gravity: f32,
                  spin: f32,
                  material: &Handle<EffectMaterial>| {
        let size = Vec3::splat(scale);
        commands.spawn((
            Particle {
                velocity,
                gravity,
                spin,
                scale: size,
                age: 0.,
                duration,
            },
            Mesh3d(palette.card.clone()),
            MeshMaterial3d(material.clone()),
            Transform {
                translation: position,
                rotation: view.rotation * Quat::from_rotation_z(spin * 0.3),
                scale: size * 0.4,
            },
        ));
    };
    *smoke_step -= clock.delta_secs();
    if *smoke_step <= 0. {
        *smoke_step = 0.085;
        for prop in props
            .0
            .iter()
            .filter(|p| !p.in_flight && p.kind == Item::Smoke)
        {
            if prop.position.distance_squared(view.translation) > 125. * 125. {
                continue;
            }
            let factor = (prop.age * 1.25).clamp(0.35, 1.);
            for _ in 0..4 {
                let drift = Vec3::new(random(), 1.3 + random(), random()) * factor;
                debris(
                    &mut commands,
                    prop.position + drift,
                    drift * 0.7,
                    1.35,
                    7.5 * factor,
                    0.1,
                    random() * 2.,
                    &palette.smoke,
                );
            }
        }
    }
    for event in events.read() {
        if count > 128 {
            continue;
        }
        let (position, normal, pieces) = match *event {
            Effect::Movement { .. } => continue,
            Effect::Shot {
                owner,
                left,
                origin,
                end,
                flash,
            } => {
                // A fixed tick can start and finish a shot between rendered
                // frames. Consume each emission once, independently of animation.
                let Some((entity, soldier, inventory, local)) =
                    actors.iter().find(|(_, s, ..)| s.id == owner)
                else {
                    continue;
                };
                let Some(weapon) = inventory.definition(&soldier.weapons) else {
                    continue;
                };
                let profile = trails::profile(&weapon.id.0);
                let draw = cadence.next(entity, profile);
                if local && inventory.ads >= 0.96 && inventory.ads_overlay(weapon).is_some() {
                    continue;
                }
                // Sample the animated barrel after this frame's pose modifiers.
                // Never substitute a camera-origin line while the rig is loading.
                let muzzle = sockets
                    .iter()
                    .find(|(_, socket)| socket.owner == entity && socket.left == left)
                    .and_then(|(bone, _)| poses.compute_global_transform(bone).ok())
                    .map(|pose| pose.translation())
                    .filter(|point| point.distance_squared(origin) < 1.5 * 1.5);
                let Some(start) = muzzle.or_else(|| (!local).then_some(origin)) else {
                    continue;
                };
                let reference = if local { view.translation } else { origin };
                if !trails::forward(reference, start, end) {
                    continue;
                }
                #[cfg(feature = "dev-tools")]
                journal.record(owner, left, start, end, draw, muzzle.is_some());
                if flash && muzzle.is_some() {
                    let class = weapon.mechanics.weapon_class.as_deref();
                    muzzle::spawn(
                        &mut commands,
                        &palette.muzzle,
                        clock.elapsed(),
                        muzzle::pose(start, end, class, random()),
                    );
                }
                if draw {
                    trails::spawn(
                        &mut commands,
                        &palette,
                        view.translation,
                        clock.elapsed(),
                        start,
                        end,
                        profile,
                    );
                }
                count += 1;
                continue;
            }
            Effect::Tracer { origin, end } => {
                trails::spawn(
                    &mut commands,
                    &palette,
                    view.translation,
                    clock.elapsed(),
                    origin,
                    end,
                    trails::profile("weapon.minigun_mp"),
                );
                count += 1;
                continue;
            }
            Effect::Spark { position, normal } => (position, normal, 4),
            Effect::Blood {
                position,
                direction,
            } => (position, direction, 6),
            Effect::Explosion { position, .. } => (position, Vec3::Y, 14),
        };
        if position.distance_squared(view.translation) > 125. * 125. {
            continue;
        }
        for index in 0..pieces {
            let wobble = Vec3::new(random(), random(), random());
            let spin = random() * std::f32::consts::PI;
            match *event {
                Effect::Blood { .. } => debris(
                    &mut commands,
                    position,
                    normal * 2.5 + wobble,
                    0.22,
                    0.4,
                    11.,
                    spin,
                    &palette.blood,
                ),
                Effect::Spark { .. } if index == 0 => debris(
                    &mut commands,
                    position,
                    normal * 0.65,
                    0.32,
                    0.48,
                    0.,
                    spin,
                    &palette.dust,
                ),
                Effect::Spark { .. } => debris(
                    &mut commands,
                    position,
                    (normal + wobble) * 2.4,
                    0.095,
                    0.068,
                    12.,
                    spin,
                    &palette.flame,
                ),
                Effect::Explosion { radius, .. } => {
                    let radius = radius.clamp(0.25, 8.);
                    let dir = wobble.normalize_or_zero();
                    if index < 6 {
                        debris(
                            &mut commands,
                            position + dir * 0.12,
                            dir * radius,
                            0.26,
                            radius * 0.9,
                            0.,
                            spin,
                            &palette.flame,
                        );
                    } else {
                        debris(
                            &mut commands,
                            position,
                            (dir + normal) * radius * 0.36,
                            1.35,
                            radius,
                            1.5,
                            spin,
                            &palette.dust,
                        );
                    }
                }
                Effect::Movement { .. } | Effect::Shot { .. } | Effect::Tracer { .. } => {
                    unreachable!()
                }
            }
            count += 1;
        }
    }
}
