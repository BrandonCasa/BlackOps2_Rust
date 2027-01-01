// Wall buys remain tied to cargo positions as the map is dressed.
use super::CARGO;
use crate::weapons::dead_air::{CORONA, CUTLASS, HARPOON, MORSE, RIPTIDE};
use bevy::prelude::*;

pub(super) struct Rack {
    pub weapon: &'static str,
    pub price: u32,
    cargo: Vec3,
}

const RACKS: [Rack; 5] = [
    Rack {
        weapon: RIPTIDE,
        price: 1250,
        cargo: CARGO[4],
    },
    Rack {
        weapon: CUTLASS,
        price: 1000,
        cargo: CARGO[5],
    },
    Rack {
        weapon: MORSE,
        price: 1750,
        cargo: CARGO[0],
    },
    Rack {
        weapon: HARPOON,
        price: 1500,
        cargo: CARGO[2],
    },
    Rack {
        weapon: CORONA,
        price: 2250,
        cargo: CARGO[3],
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

pub(super) fn racks() -> impl Iterator<Item = Rack> {
    RACKS
        .into_iter()
        .filter(|rack| crate::weapons::dead_air::available(rack.weapon))
}
