use super::*;
use crate::{
    input::{Action, ControlSettings, GameInput},
    interactions::{InteractionFocus, InteractionSearch, SelectInteraction},
    life::{LifeState, Vitality},
    player::Player,
};
use avian3d::prelude::SpatialQuery;

pub(super) struct Plugin;
impl bevy::app::Plugin for Plugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Activated>()
            .add_systems(
                crate::session::SessionTeardown,
                crate::session::clear::<Activated>,
            )
            .add_systems(
                FixedUpdate,
                (
                    select.in_set(SelectInteraction),
                    activate
                        .in_set(GameStep::Interactions)
                        .after(crate::interactions::interact)
                        .run_if(in_state(GameState::Playing)),
                ),
            );
    }
}

#[derive(Message, Clone, Copy)]
pub(super) struct Activated(pub Entity);

#[derive(Component)]
pub(super) struct UseSite {
    pub prompt: String,
    pub seconds: f32,
    pub reach: f32,
    pub enabled: bool,
    pub offset: Vec3,
    pub hint: bool,
}
impl UseSite {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            prompt: label.into(),
            seconds: 0.,
            reach: 80. * INCH,
            enabled: true,
            offset: Vec3::ZERO,
            hint: false,
        }
    }
    pub fn disabled(mut self) -> Self {
        self.enabled = false;
        self
    }
    pub fn prompt(&mut self, text: impl Into<String>, seconds: f32) {
        self.prompt = text.into();
        self.seconds = seconds;
        self.hint = false;
        self.enabled = true;
    }
    pub fn hint(&mut self, text: impl Into<String>) {
        self.prompt(text, 0.);
        self.hint = true;
    }
}

fn select(
    search: Res<InteractionSearch>,
    spatial: SpatialQuery,
    targets: Query<(Entity, &Transform, &UseSite)>,
) {
    for (entity, pose, site) in &targets {
        if !site.enabled {
            continue;
        }
        let point = pose.transform_point(site.offset);
        if let Some(score) = search.visible(&spatial, point, site.reach, 0.53, 0.22) {
            search.offer(entity, score, site.hint);
        }
    }
}

pub(super) fn activate(
    time: Res<Time<Fixed>>,
    input: Res<GameInput>,
    settings: Res<ControlSettings>,
    mut focus: ResMut<InteractionFocus>,
    players: Query<&Vitality, With<Player>>,
    targets: Query<&UseSite>,
    mut activations: MessageWriter<Activated>,
) {
    let Some(entity) = focus.target else {
        return;
    };
    let Ok(site) = targets.get(entity) else {
        return;
    };
    if !site.enabled
        || !players
            .single()
            .is_ok_and(|v| v.state() == LifeState::Standing)
    {
        focus.progress = 0.;
        return;
    }
    focus.hold_seconds = site.seconds;
    if site.hint {
        focus.prompt.clone_from(&site.prompt);
        focus.progress = 0.;
        return;
    }
    let key = settings.label(Action::Interact);
    let action = if site.seconds > 0. { "Hold" } else { "Press" };
    focus.prompt = format!("{action} [{key}] to {}", site.prompt);
    if !input.use_held || focus.latched {
        return;
    }
    focus.progress += time.delta_secs();
    if focus.progress + 0.00001 < site.seconds {
        return;
    }
    focus.latched = true;
    focus.progress = 0.;
    focus.accepted += 1;
    activations.write(Activated(entity));
}
