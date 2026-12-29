use super::*;
use crate::maps::devices::{Device, Launched};

#[derive(Component)]
pub(super) struct Spot {
    side: Side,
    index: usize,
    pose: Transform,
    device: Option<Entity>,
    fling: Option<Vec3>,
}

#[derive(Component)]
pub(super) struct Generator {
    pair: [Entity; 2],
    animations: [&'static str; 2],
    next: usize,
    delay: f32,
}

pub(super) fn setup(mut commands: Commands, game: Res<GameDefinition>) {
    let target = game.site("sq_zombie_launch_target").pose.translation;
    for (name, side) in [("pts_lion", Side::Maxis), ("pts_ghoul", Side::Richtofen)] {
        for (n, site) in game.sites.named(name).enumerate() {
            let i = if side == Side::Maxis {
                site.get("script_noteworthy")
                    .strip_prefix("lion_pair_")
                    .expect("lion pair")
                    .parse::<usize>()
                    .unwrap()
                    - 1
            } else {
                n
            };
            let fling =
                site.get("script_float").parse::<f32>().ok().map(|scale| {
                    (target - site.pose.translation).normalize() * (1024. * INCH * scale)
                });
            let point = site.pose.translation + Vec3::Y * 18. * INCH;
            commands.spawn((
                SessionEntity,
                Spot {
                    side,
                    index: i,
                    pose: site.pose,
                    device: None,
                    fling,
                },
                Transform::from_translation(point),
                UseSite::new("place lion ball on Trample Steam").disabled(),
            ));
        }
    }
}

fn matches(spot: &Transform, pad: &Transform) -> bool {
    let diff = spot.translation - pad.translation;
    diff.xz().length_squared() < (32. * INCH).powi(2)
        && diff.y.abs() < 32. * INCH
        && (spot.rotation * Vec3::X).dot(pad.rotation * Vec3::X) > 0.98
}

pub(super) fn placements(
    mut tower: ResMut<Tower>,
    mut seq: ResMut<signals::Sequence>,
    mut sites: Query<(&mut Spot, &mut UseSite), Without<Device>>,
    mut pads: Query<(Entity, &mut Device, &Transform, &mut UseSite)>,
) {
    if tower.stage != Stage::Launchers {
        for (_, mut site) in &mut sites {
            site.enabled = false;
        }
        return;
    }
    let side = tower.side.expect("launchers have a branch");
    let mut present = [false; 4];
    for (mut s, mut site) in &mut sites {
        site.enabled = false;
        if s.side != side {
            continue;
        }
        s.device = None;
        for (entity, mut pad, t, mut use_site) in &mut pads {
            if pad.recipe != Recipe::Trample || !pad.active || !matches(&s.pose, t) {
                continue;
            }
            s.device = Some(entity);
            present[s.index] = true;
            if side == Side::Maxis {
                use_site.enabled = false;
                pad.paired = true;
            } else {
                pad.fling_velocity = s.fling;
            }
            break;
        }
    }
    let count = present.iter().filter(|b| **b).count();
    if count == 4 && tower.positioned != count && side == Side::Richtofen {
        seq.fireworks(side, 1);
    }
    tower.positioned = count;
    if side != Side::Maxis || tower.carrying.is_none() {
        return;
    }
    for (spot, mut site) in &mut sites {
        let i = spot.index;
        site.enabled =
            spot.side == Side::Maxis && present[i] && present[i ^ 2] && !tower.generators[i % 2];
    }
}

pub(super) fn load(
    mut commands: Commands,
    game: Res<GameDefinition>,
    assets: Res<AssetServer>,
    mut events: MessageReader<Activated>,
    mut tower: ResMut<Tower>,
    mut seq: ResMut<signals::Sequence>,
    spots: Query<(&Spot, &UseSite)>,
) {
    for &Activated(id) in events.read() {
        let Ok((spot, site)) = spots.get(id) else {
            continue;
        };
        if !site.enabled || tower.carrying.is_none() || tower.generators[spot.index % 2] {
            continue;
        }
        let Some(buddy) = spots.iter().find_map(|(s, _)| {
            (s.side == Side::Maxis && s.index == spot.index ^ 2)
                .then_some(s.device)
                .flatten()
        }) else {
            continue;
        };
        let Some(first) = spot.device else { continue };
        let animations = [["dc", "cd"], ["ab", "ba"], ["cd", "dc"], ["ba", "ab"]][spot.index];
        let pose = Transform::from_translation(Vec3::new(2090., 3542., -675.) * INCH);
        let model = prop(
            &mut commands,
            &game,
            &assets,
            "fxanim_zom_highrise_trample_gen_mod",
            pose,
        );
        commands.entity(model).insert((
            ScriptAnimation::default(),
            Generator {
                pair: [first, buddy],
                animations,
                next: 0,
                delay: 0.,
            },
        ));
        tower.carrying = None;
        tower.generators[spot.index % 2] = true;
        seq.fireworks(Side::Maxis, 2);
        if tower.generators == [true; 2] {
            seq.start_dragon(&mut tower);
        }
    }
}

pub(super) fn animate(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut generators: Query<(Entity, &mut Generator, &mut ScriptAnimation), Without<Device>>,
    mut pads: Query<(&mut Device, &mut ScriptAnimation, &Transform)>,
) {
    for (id, mut g, mut anim) in &mut generators {
        g.delay -= time.delta_secs();
        if g.delay > 0. {
            continue;
        }
        let Ok((mut pad, mut animation, t)) = pads.get_mut(g.pair[g.next]) else {
            commands.entity(id).despawn();
            continue;
        };
        let letter = g.animations[g.next];
        anim.play(
            format!("fxanim_zom_highrise_trample_gen_{letter}_anim"),
            false,
        );
        pad.fling_ball(&mut commands, &mut animation, *t);
        g.next ^= 1;
        g.delay += motion::wait(if matches!(letter, "ab" | "cd") {
            119. / 30.
        } else {
            4.
        });
    }
}

pub(super) fn flings(
    mut events: MessageReader<Launched>,
    mut tower: ResMut<Tower>,
    mut seq: ResMut<signals::Sequence>,
    spots: Query<&Spot>,
    zombies: Query<(), With<Zombie>>,
) {
    for event in events.read() {
        if tower.stage != Stage::Launchers
            || tower.side != Some(Side::Richtofen)
            || !zombies.contains(event.actor)
            || !spots.iter().any(|s| s.device == Some(event.device))
        {
            continue;
        }
        tower.launched += 1;
        if tower.launched >= 16 && tower.positioned == 4 && seq.delay_pads <= 0. {
            seq.fireworks(Side::Richtofen, 2);
            seq.start_dragon(&mut tower);
        }
    }
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &mut World, data: &mut serde_json::Value) {
    data["stations"] = serde_json::json!(
        world
            .query::<(Entity, &Spot)>()
            .iter(world)
            .map(
                |(e, s)| serde_json::json!({"index":s.index,"side":s.side,"entity":e.to_bits(),
            "position":s.pose.translation,"forward":s.pose.rotation*Vec3::X,
            "device":s.device.map(Entity::to_bits)})
            )
            .collect::<Vec<_>>()
    );
}

#[test]
fn pad_requires_alignment_range_and_the_right_floor() {
    let spot = Transform::IDENTITY;
    assert!(matches(&spot, &spot));
    assert!(matches(
        &spot,
        &Transform::from_rotation(Quat::from_rotation_y(0.19))
    ));
    assert!(!matches(
        &spot,
        &Transform::from_rotation(Quat::from_rotation_y(0.21))
    ));
    assert!(!matches(&spot, &Transform::from_xyz(0., 2., 0.)));
    assert!(!matches(&spot, &Transform::from_xyz(32. * INCH, 0., 0.)));
}
