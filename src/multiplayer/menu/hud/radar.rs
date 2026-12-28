use super::{
    DARK, ENEMY, FRIEND, LocalPlayer, MatchRules, MenuFont, ORANGE, Soldier, Vitality, canvas,
    frame, health, icon, label, rect, short,
};
use crate::{
    multiplayer::{
        Level, MatchConfig,
        combat::CombatCamera,
        menu::view::sprite,
        network::MAX_PLAYERS,
        rules::{Mode, Objective, ObjectiveState},
    },
    player::Player,
};
use bevy::prelude::*;

const START: Vec2 = Vec2::new(55., 46.);
const EDGE: f32 = 160.;

#[derive(Component)]
enum Marker {
    Player(usize),
    Objective(usize),
    Waypoint(usize),
    Label(usize),
    Progress(usize),
    Map,
}

pub(super) fn setup(
    mut commands: Commands,
    config: Res<MatchConfig>,
    level: Res<Level>,
    face: Res<MenuFont>,
    server: Res<AssetServer>,
) {
    let map_visible = !config.settings.hardcore
        && level.minimap.is_some()
        && config.level_root().join("minimap.png").is_file();
    let maximum = match config.mode {
        Mode::Domination => 3,
        Mode::KillConfirmed => MAX_PLAYERS as usize,
        Mode::SearchAndDestroy | Mode::Demolition | Mode::CaptureTheFlag => 2,
        Mode::OneFlag | Mode::Hardpoint | Mode::Headquarters => 1,
        _ => 0,
    };
    commands
        .spawn((canvas(), GlobalZIndex(26), Pickable::IGNORE))
        .with_children(|root| {
            root.spawn(frame()).with_children(|p| {
                if map_visible {
                    p.spawn((
                        rect(START.x - 3., START.y - 3., EDGE + 6., EDGE + 6.),
                        BackgroundColor(DARK),
                    ));
                    p.spawn((
                        Marker::Map,
                        sprite(
                            &server,
                            format!("levels/{}/minimap.png", config.map),
                            Color::WHITE.with_alpha(0.85),
                        ),
                        rect(START.x, START.y, EDGE, EDGE),
                    ));
                    for index in 0..MAX_PLAYERS as usize {
                        p.spawn((
                            Marker::Player(index),
                            icon(&server, "player", Color::WHITE),
                            rect(0., 0., 14., 14.),
                            Visibility::Hidden,
                        ));
                    }
                }
                for index in 0..maximum {
                    if map_visible {
                        p.spawn((
                            Marker::Objective(index),
                            icon(&server, "waypoint", Color::WHITE),
                            rect(0., 0., 12., 12.),
                            Visibility::Hidden,
                        ));
                    }
                    p.spawn((
                        Marker::Waypoint(index),
                        icon(&server, "waypoint", Color::WHITE),
                        rect(0., 0., 26., 26.),
                        Visibility::Hidden,
                    ));
                    p.spawn((
                        Marker::Label(index),
                        label(&face, "", 17., Color::WHITE),
                        rect(0., 0., 116., 24.),
                        Visibility::Hidden,
                    ))
                    .insert(TextLayout::no_wrap().with_justify(Justify::Center));
                    p.spawn((
                        Marker::Progress(index),
                        BackgroundColor(ORANGE),
                        rect(0., 0., 0., 3.),
                        Visibility::Hidden,
                    ));
                }
            });
        });
}

fn point(position: Vec3, bounds: [[f32; 2]; 2]) -> Option<Vec2> {
    let start = Vec2::from_array(bounds[0]);
    let size = Vec2::from_array(bounds[1]) - start;
    let uv = (position.xz() - start) / size;
    uv.is_finite()
        .then(|| START + uv.clamp(Vec2::ZERO, Vec2::ONE) * EDGE)
}

fn tint(objective: &Objective, team: u8) -> Color {
    if objective.contested {
        return ORANGE;
    }
    match objective.owner {
        Some(owner) if owner == team => FRIEND,
        Some(_) => ENEMY,
        None => Color::WHITE,
    }
}

type Dot = (Vec2, Color, f32);

pub(super) fn update(
    level: Res<Level>,
    rules: Res<MatchRules>,
    local: Query<&Soldier, With<LocalPlayer>>,
    players: Query<(&Transform, &Player, &Soldier, &Vitality)>,
    cameras: Query<(&Camera, &GlobalTransform), With<CombatCamera>>,
    scale: Res<UiScale>,
    mut markers: Query<(
        &Marker,
        &mut Node,
        &mut UiTransform,
        &mut Visibility,
        Option<&mut ImageNode>,
        Option<&mut Text>,
        Option<&mut TextColor>,
    )>,
) {
    let Ok(me) = local.single() else { return };
    if markers.is_empty() {
        return;
    }
    let radar = level
        .minimap
        .filter(|_| !me.jammed() && !rules.settings.hardcore);
    let mut dots: [Option<Dot>; MAX_PLAYERS as usize] = [None; MAX_PLAYERS as usize];
    if let Some(bounds) = radar {
        for (slot, (pose, player, soldier, vitality)) in dots.iter_mut().zip(&players) {
            if health(vitality) == 0 {
                continue;
            }
            let color = if soldier.id == me.id {
                ORANGE
            } else if rules.mode.team_based() && soldier.team == me.team {
                FRIEND
            } else if me.reveals(soldier) {
                ENEMY
            } else {
                continue;
            };
            *slot = point(pose.translation, bounds).map(|xy| (xy, color, -player.yaw));
        }
    }
    let project = |p: Vec3| {
        let (camera, transform) = cameras.single().ok()?;
        let size = camera.logical_viewport_size()?;
        let pos = camera
            .world_to_viewport(transform, p + Vec3::Y * 1.3)
            .ok()?;
        let xy = (pos - size * 0.5) / scale.0 + Vec2::new(640., 360.);
        (xy.x > 55. && xy.x < 1225. && xy.y > 60. && xy.y < 650.).then_some(xy)
    };
    for (marker, mut node, mut transform, mut visibility, image, text, text_color) in &mut markers {
        let mut show = |active| {
            visibility.set_if_neq(if active {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            });
        };
        let (xy, color, rotation) = match *marker {
            Marker::Map => {
                show(radar.is_some());
                continue;
            }
            Marker::Player(slot) => {
                let Some((pos, color, rotation)) = dots[slot] else {
                    show(false);
                    continue;
                };
                (pos - Vec2::splat(7.), color, rotation)
            }
            Marker::Objective(i) | Marker::Waypoint(i) | Marker::Label(i) | Marker::Progress(i) => {
                let Some(target) = rules
                    .objectives
                    .get(i)
                    .filter(|o| o.state != ObjectiveState::Destroyed)
                else {
                    show(false);
                    continue;
                };
                let color = tint(target, me.team);
                if matches!(marker, Marker::Objective(_)) {
                    let Some(pos) = radar.and_then(|bounds| point(target.position, bounds)) else {
                        show(false);
                        continue;
                    };
                    (pos - Vec2::splat(6.), color, 0.)
                } else {
                    let Some(pos) = project(target.position) else {
                        show(false);
                        continue;
                    };
                    let point = match marker {
                        Marker::Label(_) => {
                            if let Some(mut text) = text
                                && text.0 != target.label
                            {
                                text.0 = short(&target.label, 13);
                            }
                            if let Some(mut ink) = text_color
                                && ink.0 != color
                            {
                                ink.0 = color;
                            }
                            pos - Vec2::new(58., 37.)
                        }
                        Marker::Progress(_) if target.progress > 0. => {
                            let width = px(50. * target.progress.clamp(0., 1.));
                            if node.width != width {
                                node.width = width;
                            }
                            pos + Vec2::new(-25., 18.)
                        }
                        Marker::Progress(_) => {
                            show(false);
                            continue;
                        }
                        _ => pos - Vec2::splat(13.),
                    };
                    (point, color, 0.)
                }
            }
        };
        show(true);
        if node.left != px(xy.x) {
            node.left = px(xy.x);
        }
        if node.top != px(xy.y) {
            node.top = px(xy.y);
        }
        let angle = Rot2::radians(rotation);
        if transform.rotation != angle {
            transform.rotation = angle;
        }
        if let Some(mut image) = image
            && image.color != color
        {
            image.color = color;
        }
    }
}

#[test]
fn minimap_uses_world_xz_and_clamps_out_of_bounds() {
    let bounds = [[-20., -10.], [20., 30.]];
    assert_eq!(
        point(Vec3::new(0., 123., 10.), bounds),
        Some(START + Vec2::splat(EDGE / 2.))
    );
    assert_eq!(
        point(Vec3::new(-80., 0., 30.), bounds),
        Some(START + Vec2::new(0., EDGE))
    );
    assert_eq!(point(Vec3::ZERO, [[0.; 2]; 2]), None);
}
