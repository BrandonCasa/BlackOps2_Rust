//! The Jammer keeps the actor's normal body and hitboxes. Its shoulder
//! speakers and levitating phased array have no additional collision.
use super::*;
use std::f32::consts::{FRAC_PI_2, TAU};

#[derive(Component)]
pub(super) enum Piece {
    Speakers,
    Array,
    Warning(usize, bool),
}

pub(super) fn build(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<Surface>>,
) {
    let steel = materials.add(stage::surface(Color::srgb_u8(32, 41, 58)));
    let brass = materials.add(stage::surface(Color::srgb_u8(198, 121, 62)));
    let mut plasma = stage::surface(Color::BLACK);
    plasma.base.emissive = LinearRgba::rgb(0.54, 0.012, 0.24);
    let hot = materials.add(plasma);
    let cube = meshes.add(Cuboid::default());
    let drum = meshes.add(Cylinder::new(1., 1.));
    let halo = meshes.add(Torus::new(0.46, 0.5));
    // Allocate one rig for the entire session, including rematches.
    let speakers = commands
        .spawn((
            SessionEntity,
            Piece::Speakers,
            Transform::IDENTITY,
            Visibility::Hidden,
        ))
        .id();
    let array = commands
        .spawn((
            SessionEntity,
            Piece::Array,
            Transform::IDENTITY,
            Visibility::Hidden,
        ))
        .id();
    let mut part =
        |root: Entity, shape: &Handle<Mesh>, finish: &Handle<Surface>, pos, scale, rotation| {
            commands.spawn((
                ChildOf(root),
                Mesh3d(shape.clone()),
                MeshMaterial3d(finish.clone()),
                Transform::from_translation(pos)
                    .with_scale(scale)
                    .with_rotation(rotation),
            ));
        };
    for side in [-1., 1.] {
        let p = Vec3::new(0.43 * side, 0.4, 0.);
        part(
            speakers,
            &cube,
            &steel,
            p,
            Vec3::new(0.38, 0.55, 0.42),
            Quat::IDENTITY,
        );
        for y in [-0.23, 0.23] {
            part(
                speakers,
                &cube,
                &brass,
                p + Vec3::Y * y,
                Vec3::new(0.39, 0.042, 0.43),
                Quat::IDENTITY,
            );
        }
        // Mirrored resonator cones remain recognizable as the host turns.
        for face in [-1., 1.] {
            for (z, radius, color) in [
                (0.22, 0.16, &hot),
                (0.245, 0.123, &steel),
                (0.26, 0.061, &hot),
            ] {
                part(
                    speakers,
                    &drum,
                    color,
                    p + Vec3::Z * (face * z),
                    Vec3::new(radius, 0.03, radius),
                    Quat::from_rotation_x(FRAC_PI_2),
                );
            }
        }
        let socket = p + Vec3::new(0.09 * side, 0.58, 0.);
        part(
            speakers,
            &drum,
            &brass,
            socket,
            Vec3::new(0.025, 0.72, 0.025),
            Quat::IDENTITY,
        );
        part(
            speakers,
            &drum,
            &hot,
            socket + Vec3::Y * 0.36,
            Vec3::new(0.045, 0.14, 0.045),
            Quat::IDENTITY,
        );
    }
    for y in [-0.07, 0.07] {
        part(array, &halo, &hot, Vec3::Y * y, Vec3::ONE, Quat::IDENTITY);
    }
    for i in 0..8 {
        let rot = Quat::from_rotation_y(i as f32 * TAU / 8.);
        let p = rot * (Vec3::X * 0.48);
        part(array, &cube, &brass, p, Vec3::new(0.12, 0.22, 0.085), rot);
        let blade = rot * Quat::from_rotation_z(-0.35);
        part(
            array,
            &cube,
            &hot,
            p + blade * Vec3::Y * 0.26,
            Vec3::new(0.045, if i % 2 == 0 { 0.45 } else { 0.29 }, 0.055),
            blade,
        );
    }
    let border = meshes.add(Annulus::new(0.925, 1.).mesh().resolution(64));
    for i in 0..3 {
        for sweep in [false, true] {
            commands.spawn((
                SessionEntity,
                Piece::Warning(i, sweep),
                Mesh3d(border.clone()),
                MeshMaterial3d(hot.clone()),
                Visibility::Hidden,
                Transform::from_rotation(Quat::from_rotation_x(-FRAC_PI_2)),
            ));
        }
    }
}

pub(super) fn animate(
    time: Res<Time>,
    trial: Res<Trial>,
    actors: Query<&Transform, With<Zombie>>,
    mut parts: Query<(&Piece, &mut Transform, &mut Visibility), Without<Zombie>>,
) {
    if !matches!(trial.phase, Phase::Duel { .. }) && !trial.is_changed() {
        return;
    }
    for (piece, mut pose, mut shown) in &mut parts {
        let Phase::Duel {
            host,
            remaining,
            blast,
        } = trial.phase
        else {
            shown.set_if_neq(Visibility::Hidden);
            continue;
        };
        let Ok(actor) = actors.get(host) else {
            shown.set_if_neq(Visibility::Hidden);
            continue;
        };
        match *piece {
            Piece::Speakers => {
                pose.translation = actor.translation;
                pose.rotation = actor.rotation;
            }
            Piece::Array => {
                pose.translation = actor.translation
                    + Vec3::Y * (1.34 + 0.065 * (time.elapsed_secs_wrapped() * 3.).sin());
                pose.rotation = Quat::from_rotation_y(time.elapsed_secs_wrapped() * 1.7);
            }
            Piece::Warning(i, sweep) => {
                let Some(v) = blast.filter(|v| i < v.count) else {
                    shown.set_if_neq(Visibility::Hidden);
                    continue;
                };
                pose.translation = v.targets[i];
                let shrink = if sweep {
                    pose.translation.y += 0.009;
                    (remaining / v.delay).clamp(0.03, 1.)
                } else {
                    1.
                };
                pose.scale = Vec3::splat(RADIUS * shrink);
            }
        }
        shown.set_if_neq(Visibility::Inherited);
    }
}
