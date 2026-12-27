use crate::origins::ContentId;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::btree_map::{BTreeMap, Entry};
#[derive(Deserialize, Clone)]
pub struct PartDefinition {
    pub id: ContentId,
    pub family: String,
    pub presentation: ContentId,
    pub dig_zone: Option<String>,
    pub initial_misses: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "snake_case", tag = "state")]
pub enum PartState {
    Consumed,
    Available { entity: u64 },
    Owned { player: u64 },
}

#[derive(Default, Serialize, Resource)]
pub struct Parts {
    pub pieces: BTreeMap<String, PartState>,
}

impl Parts {
    pub fn reveal(&mut self, id: &str, entity: Entity) -> bool {
        let Entry::Vacant(slot) = self.pieces.entry(id.to_owned()) else {
            return false;
        };
        slot.insert(PartState::Available {
            entity: entity.to_bits(),
        });
        true
    }
    pub fn take(&mut self, id: &str, entity: Entity, owner: Entity) -> bool {
        let Some(slot) = self.pieces.get_mut(id) else {
            return false;
        };
        match slot {
            PartState::Available { entity: key } if *key == entity.to_bits() => {
                *slot = PartState::Owned {
                    player: owner.to_bits(),
                };
                true
            }
            _ => false,
        }
    }
}
