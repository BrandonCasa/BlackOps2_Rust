//! Cargo-mounted armoury. The prompt, pickup and illuminated nameplate
//! share one position, with no extra rigid bodies in the walking lanes.
use super::{
    CARGO,
    stage::rig::{GLOW, Model},
};
use crate::weapons::dead_air::{CORONA, CUTLASS, HARPOON, MORSE, RIPTIDE};
use bevy::prelude::*;

pub(super) struct Rack {
    pub weapon: &'static str,
    pub price: u32,
    cargo: Vec3,
    label: &'static str,
    lamp: u32,
}

pub(super) const RACKS: [Rack; 5] = [
    Rack {
        weapon: RIPTIDE,
        price: 1250,
        cargo: CARGO[4],
        label: "RIPTIDE",
        lamp: 0x53e4ff,
    },
    Rack {
        weapon: CUTLASS,
        price: 1000,
        cargo: CARGO[5],
        label: "CUTLASS",
        lamp: 0xff925f,
    },
    Rack {
        weapon: MORSE,
        price: 1750,
        cargo: CARGO[0],
        label: "MORSE",
        lamp: 0xffdb78,
    },
    Rack {
        weapon: HARPOON,
        price: 1500,
        cargo: CARGO[2],
        label: "HARPOON",
        lamp: 0x93ffce,
    },
    Rack {
        weapon: CORONA,
        price: 2250,
        cargo: CARGO[3],
        label: "CORONA",
        lamp: 0xff6335,
    },
];

impl Rack {
    pub(super) fn outward(&self) -> Vec3 {
        if self.cargo.z > 0. {
            Vec3::NEG_Z
        } else {
            Vec3::Z
        }
    }

    pub(super) fn mount(&self) -> Vec3 {
        self.cargo + self.outward() * 1.25 + Vec3::Y * 0.89
    }
}

pub(super) fn build(model: &mut Model) {
    const FRAME: u32 = 0x68787c | Model::METAL;
    const LINER: u32 = 0x121c20;
    for rack in RACKS {
        let n = rack.outward();
        let right = Vec3::Y.cross(n);
        let backing = rack.mount() - n * 0.15;
        model.panel(backing, Vec3::new(2.32, 1.17, 0.116), LINER);
        let face = backing + n * 0.066;
        for row in -4..=3 {
            model.panel(
                face + Vec3::Y * (row as f32 * 0.085),
                Vec3::new(2.14, 0.012, 0.014),
                0x39494f,
            );
        }
        // Contrast dark receivers with a recessed enamel insert.
        let insert = face + n * 0.024;
        model.panel(
            insert,
            Vec3::new(1.66, 0.37, 0.026),
            0x8b9c9d | Model::CERAMIC,
        );
        for side in [-1., 1.] {
            for y in [-0.14, 0.14] {
                let rivet = insert + right * (side * 0.78) + Vec3::Y * y;
                model.tube(rivet, rivet + n * 0.021, 0.014, FRAME);
            }
            let end = face + Vec3::X * (side * 1.12);
            model.panel(end, Vec3::new(0.074, 1.2, 0.083), FRAME);
            model.panel(
                end + n * 0.046,
                Vec3::new(0.022, 0.81, 0.009),
                rack.lamp | GLOW,
            );
            model.panel(
                face + Vec3::Y * (0.57 * side),
                Vec3::new(2.32, 0.05, 0.095),
                FRAME,
            );
        }
        // The short guns' origins sit near their muzzles. Seat the prongs
        // under the grip and barrel, in sign-facing space.
        let supports = match rack.weapon {
            RIPTIDE => [-0.32, -0.035],
            CORONA => [-0.21, 0.015],
            HARPOON => [-0.33, 0.26],
            _ => [-0.2, 0.2],
        };
        for x in supports {
            let hook = insert + right * x - Vec3::Y * 0.092;
            let lip = hook + n * 0.116;
            model.beam(hook, lip, 0.032, FRAME);
            model.beam(lip, lip + Vec3::Y * 0.084, 0.032, FRAME);
            model.panel(lip + Vec3::Y * 0.074, Vec3::splat(0.037), 0x201c19);
        }
        let header = face + Vec3::Y * 0.415;
        model.sign(
            rack.label,
            header - right * 0.29 + n * 0.02,
            n,
            0.17,
            rack.lamp,
        );
        // Keep the price above the weapon, clear of the interaction prompt.
        let plate = header + right * 0.75;
        model.panel(plate, Vec3::new(0.57, 0.212, 0.05), FRAME);
        model.panel(plate + n * 0.025, Vec3::new(0.54, 0.185, 0.016), LINER);
        model.sign(
            &rack.price.to_string(),
            plate + n * 0.046,
            n,
            0.13,
            0xffdda6,
        );
    }
}
