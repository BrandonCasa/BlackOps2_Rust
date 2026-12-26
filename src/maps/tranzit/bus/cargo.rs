//! Carried items keep world-space Transforms for the common fuse, proximity
//! and pickup systems. The vehicle is their reference frame while riding.
use super::*;
use crate::{equipment::Grenade, mines::PlantedMine, powerups::Pickup};

#[derive(Component)]
pub(super) struct Mount {
    local: Transform,
    previous: Vec3,
}

// Bus coordinates from bussetup and attachpoweruptobus. Push edge drops
// towards the aisle, then raise buried drops into reach of a passenger.
fn pickup(p: Vec3) -> Option<Vec3> {
    let axis = Vec3::X * p.x.clamp(-11. * INCH, 296. * INCH);
    let distance = p.xz().distance_squared(axis.xz());
    if distance > (138. * INCH).powi(2) {
        return None;
    }
    let driver = inches(276., 28., 0.);
    let mut result = p;
    if distance > (88. * INCH).powi(2)
        || p.xz().distance_squared(driver.xz()) < (100. * INCH).powi(2)
    {
        result += (axis - p).normalize_or_zero() * (60. * INCH);
    }
    if result.y < 61. * INCH {
        result.y = 61. * INCH;
    } else if result.y > 220. * INCH {
        result.y = 96. * INCH;
    }
    Some(result)
}

pub(super) fn carry(
    mut commands: Commands,
    game: Res<GameDefinition>,
    buses: Query<&Transform, With<Bus>>,
    mut items: Query<
        (
            Entity,
            &mut Transform,
            Option<&mut Mount>,
            Has<Pickup>,
            Has<assembly::Part>,
            Option<&Grenade>,
        ),
        (
            Without<Bus>,
            Or<(
                With<Mount>,
                Added<Pickup>,
                Added<PlantedMine>,
                (Added<assembly::Part>, Without<jet::Loose>),
                Added<jet::Landed>,
                With<Grenade>,
            )>,
        ),
    >,
) {
    let Ok(bus) = buses.single() else { return };
    for (id, mut pose, mount, is_drop, is_part, grenade) in &mut items {
        if let Some(mut mount) = mount {
            // A Jet Gun can pull a powerup away. Scattered parts also
            // return to their original spawn after six minutes.
            if (is_drop || is_part) && pose.translation.distance_squared(mount.previous) > 0.000001
            {
                commands.entity(id).remove::<Mount>();
                continue;
            }
            pose.set_if_neq(bus.mul_transform(mount.local));
            mount.previous = pose.translation;
            continue;
        }
        let mut point = local(bus, pose.translation);
        if is_drop {
            let Some(offset) = pickup(point) else {
                continue;
            };
            point = offset;
        } else {
            if !(-86. ..378.).contains(&(point.x / INCH))
                || point.z.abs() > 67. * INCH
                || !(29. ..163.).contains(&(point.y / INCH))
            {
                continue;
            }
            if let Some(g) = grenade {
                // Adhesive grenades are already parented to their hit entity,
                // including zombies. Loose grenades ride only after settling.
                if !g.settled()
                    || game
                        .content
                        .weapons
                        .iter()
                        .find(|w| w.id == g.definition)
                        .and_then(|w| w.throwable.as_ref())
                        .is_some_and(|t| t.sticky)
                {
                    continue;
                }
            }
        }
        let relative = Transform::from_translation(point)
            .with_rotation(bus.rotation.inverse() * pose.rotation)
            .with_scale(pose.scale);
        pose.translation = bus.transform_point(point);
        commands.entity(id).insert(Mount {
            local: relative,
            previous: pose.translation,
        });
    }
}
