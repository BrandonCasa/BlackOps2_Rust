use bevy::prelude::*;

/// The four native script vectors upload directly. Unset slots read as zero.
#[derive(Component, Default)]
pub(crate) struct CueParameters {
    pub vectors: [Vec4; 4],
}

impl CueParameters {
    pub fn single(slot: usize, value: Vec4) -> Self {
        let mut inputs = Self::default();
        inputs.vectors[slot] = value;
        inputs
    }

    pub fn eyes(inputs: Mut<Self>, enabled: bool) {
        inputs
            .map_unchanged(|cue| &mut cue.vectors[2])
            .set_if_neq(Vec4::new(0., if enabled { 3. } else { 0.25 }, 0., 0.));
    }
}

#[test]
fn changing_eye_glow_preserves_effects_and_skips_unchanged_uploads() {
    let mut world = World::new();
    let entity = world.spawn(CueParameters::single(3, Vec4::ONE)).id();
    for (enabled, changed, value) in [(true, true, 3.), (true, false, 3.), (false, true, 0.25)] {
        world.clear_trackers();
        CueParameters::eyes(world.get_mut(entity).unwrap(), enabled);
        let cue = world.entity(entity).get_ref::<CueParameters>().unwrap();
        assert_eq!(cue.is_changed(), changed);
        assert_eq!(
            cue.vectors,
            [Vec4::ZERO, Vec4::ZERO, Vec4::Y * value, Vec4::ONE]
        );
    }
}
