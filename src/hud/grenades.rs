use super::{
    native,
    origins::{Field, HudRoot},
};
use crate::{
    GameState,
    assets::GameDefinition,
    equipment::{Grenade, blast_blocked},
    life::{LifeState, Vitality},
    player::Player,
};
use avian3d::prelude::SpatialQuery;
use bevy::prelude::*;

#[derive(Component)]
enum Warning {
    Frag,
    Sticky,
    Pointer,
}

pub(super) fn install(app: &mut App) {
    app.add_systems(Update, (setup, update).chain());
}

fn setup(
    mut commands: Commands,
    roots: Query<Entity, Added<HudRoot>>,
    game: Option<Res<GameDefinition>>,
    server: Res<AssetServer>,
) {
    let (Ok(root), Some(game)) = (roots.single(), game) else {
        return;
    };
    // The 480-line HUD places a 25-unit icon 50 units below the crosshair.
    for (marker, texture, size) in [
        (Warning::Frag, "hud_us_grenade", 37.5),
        (Warning::Sticky, "hud_sticky_grenade_32", 37.5),
        (Warning::Pointer, "hud_arrow_down", 70.),
    ] {
        commands.spawn((
            marker,
            ChildOf(root),
            GlobalZIndex(36),
            Visibility::Hidden,
            Pickable::IGNORE,
            native::image(&game, &server, texture),
            native::rect(640. - size * 0.5, 435. - size * 0.5, size, size),
        ));
    }
}

fn update(
    state: Res<State<GameState>>,
    game: Option<Res<GameDefinition>>,
    players: Query<(Entity, &Player, &Transform, &Vitality)>,
    grenades: Query<(&Grenade, &Transform)>,
    actors: Query<(), With<Vitality>>,
    query: SpatialQuery,
    mut markers: Query<(&Warning, &mut ImageNode, &mut UiTransform, &mut Visibility)>,
    mut labels: Query<(&Field, &mut Visibility), Without<Warning>>,
) {
    let (Ok((owner, player, pose, health)), Some(game)) = (players.single(), game) else {
        return;
    };
    let threat = if **state == GameState::Playing && health.state() == LifeState::Standing {
        grenades
            .iter()
            .filter_map(|(grenade, transform)| {
                let tuning = grenade.warning(&game)?;
                let delta = transform.translation - pose.translation;
                if delta.length_squared() > tuning.radius.powi(2)
                    || blast_blocked(
                        &query,
                        transform.translation,
                        -delta,
                        grenade.owner,
                        owner,
                        |e| actors.contains(e),
                    )
                {
                    return None;
                }
                Some((grenade.remaining, tuning.sticky, delta))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
    } else {
        None
    };
    // The reload hint occupies the same space below the crosshair.
    for (field, mut visibility) in &mut labels {
        if matches!(field, Field::Reload) {
            visibility.set_if_neq(if threat.is_some() {
                Visibility::Hidden
            } else {
                Visibility::Inherited
            });
        }
    }
    for (marker, mut icon, mut transform, mut visibility) in &mut markers {
        let active = threat.is_some_and(|(remaining, sticky, delta)| match marker {
            Warning::Frag => !sticky,
            Warning::Sticky => sticky,
            Warning::Pointer => {
                let local = Quat::from_rotation_y(-player.yaw) * delta;
                let rotation = Rot2::radians((-local.x).atan2(local.z));
                // The arrow occupies the bottom of its square. Pivot around the grenade.
                let offset = rotation * Vec2::Y * 9.;
                transform.rotation = rotation;
                transform.translation = Val2::px(offset.x, offset.y);
                let pulse = (remaining * std::f32::consts::TAU * 2.).cos();
                icon.color = Color::srgba(1., 0.12, 0.06, 0.85 + 0.15 * pulse);
                local.xz().length_squared() > 0.001
            }
        });
        visibility.set_if_neq(if active {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}
