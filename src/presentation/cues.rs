use bevy::prelude::*;

#[derive(Component, Default)]
pub(crate) struct CueParameters {
    pub script_vectors: [[f32; 4]; 4],
    pub script_available: u8,
    pub luminous_channel: Option<(usize, usize)>,
}
