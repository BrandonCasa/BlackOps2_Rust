//! Landmarks beyond the rail. The Fresnel lantern faces the theatre and
//! the thing behind the broken containment tanks surfaces by the ward.
use super::rig::Model;
use bevy::prelude::*;
use std::f32::consts::TAU;

const IRON: u32 = 0x182730;
const INK: u32 = 0x2a162a;
const ROSE: u32 = 0x1ff3157;
const LENS: u32 = 0x1ffdb78;

pub(super) fn headland() -> Model {
    let mut m = Model::default();
    for i in 0..19 {
        let t = i as f32 * 2.4;
        let (x, z) = t.sin_cos();
        let r = 4.8 + (i % 5) as f32;
        let p = Vec3::new(x * r, -5., z * r);
        m.add(
            Cuboid::new(5., 6. + (i % 4) as f32, 5.).into(),
            p,
            Quat::from_euler(EulerRot::YXZ, t, 0.45 * x, 0.4 * z),
            0x253039,
        );
    }
    m.tube(Vec3::NEG_Y * 5., Vec3::ZERO, 6., IRON);
    for i in 0..7 {
        let base = Vec3::Y * (i as f32 * 2.2);
        let r = 3.2 - i as f32 * 0.17;
        m.tube(
            base,
            base + Vec3::Y * 2.2,
            r,
            if i % 2 == 0 { 0xddd7ae } else { 0xa53023 },
        );
        let window = base + Vec3::new(r, 1., 0.);
        m.panel(window, Vec3::new(0.14, 1.55, 0.98), IRON);
        if i % 3 != 1 {
            m.panel(window + Vec3::X * 0.08, Vec3::new(0.03, 1.16, 0.59), LENS);
        }
    }
    let sill = Vec3::Y * 15.4;
    m.tube(sill, sill + Vec3::Y * 0.4, 3.5, IRON);
    for i in 0..16 {
        let (x, z) = (TAU * i as f32 / 16.).sin_cos();
        let p = sill + Vec3::new(x, 0., z) * 3.37;
        m.beam(p, p + Vec3::Y * 1.6, 0.09, IRON);
    }
    for y in [1., 1.6] {
        m.hoop(sill + Vec3::Y * y, Vec3::Y, 3.38, 0.062, IRON);
    }
    m
}

pub(super) fn fresnel() -> Model {
    let mut m = Model::default();
    m.tube(Vec3::NEG_Y * 1.52, Vec3::Y * 1.5, 1.9, IRON);
    for i in 0..7 {
        let p = Vec3::new(1.85, i as f32 * 0.32 - 0.96, 0.);
        m.tube(p, p + Vec3::X * 0.32, 1.08 - 0.55 * p.y.abs(), LENS);
    }
    m.tube(Vec3::Y * 1.5, Vec3::Y * 1.85, 2.65, 0xa53023);
    m.add(
        Cone::new(2.65, 1.9).into(),
        Vec3::Y * 2.8,
        Quat::IDENTITY,
        0x70281c,
    );
    m.tube(Vec3::Y * 3., Vec3::Y * 6., 0.075, IRON);
    m.tube(Vec3::Y * 6., Vec3::Y * 6.38, 0.16, ROSE);
    m
}

// Each arm is built along a curled centre line. Tangents orient the
// suction cups and spines to the skin even where the tip turns back.
pub(super) fn arm() -> Model {
    let mut m = Model::default();
    let curve = |t: f32| Vec3::new(0., 19. * t - 5.3 * t.powi(6), (t * 5.1).sin() * 3.1);
    for i in 0..24 {
        let t = i as f32 / 24.;
        let a = curve(t);
        let b = curve(t + 1. / 24.);
        let axis = (b - a).normalize();
        let across = axis.cross(Vec3::X);
        let r = 1.52 - 1.39 * t;
        m.tube(
            a - axis * 0.18,
            b + axis * 0.18,
            r,
            if i % 3 == 0 { 0x522c47 } else { INK },
        );
        if i % 2 == 0 {
            m.hoop(a, axis, r, 0.035, 0x8a3651);
            let spine = a + across * r;
            m.add(
                Cone::new(r * 0.22, r * 0.85).into(),
                spine + across * r * 0.29,
                Quat::from_rotation_arc(Vec3::Y, across),
                0xb5a177,
            );
        }
        for sign in [-1., 1.] {
            let normal = (Vec3::NEG_X + across * sign * 0.45).normalize();
            let pos = a + normal * r;
            m.hoop(
                pos,
                normal,
                0.2 * r,
                r * 0.061,
                if i % 4 == 0 { ROSE } else { 0xc27188 },
            );
        }
    }
    m
}
