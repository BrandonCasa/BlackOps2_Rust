use super::*;
use crate::{
    access::DoorProp, environment::brushes::MapBrush, origins::content::InteractionAction,
};
use std::collections::BTreeMap;

impl Site {
    pub(super) fn door_end(&self) -> Transform {
        let mut end = self.pose;
        if let Some(angles) = self.fields.get("script_angles") {
            end.rotation = native_angles(angles);
        }
        if let Some(offset) = self.fields.get("script_vector") {
            let mut values = offset.split_whitespace().map(|s| s.parse::<f32>().unwrap());
            let (x, y, z) = (
                values.next().unwrap(),
                values.next().unwrap(),
                values.next().unwrap(),
            );
            end.translation += Vec3::new(x, z, -y) * INCH;
        }
        end
    }
}

pub(crate) fn assemble(
    mut commands: Commands,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    brushes: Query<(Entity, &MapBrush)>,
) {
    let mut targets = BTreeMap::new();
    for interaction in &game.content.interactions {
        let InteractionAction::Door { connection, .. } = &interaction.action else {
            continue;
        };
        let definition = game
            .access
            .doors
            .iter()
            .find(|d| &d.connection == connection)
            .expect("door connection");
        if game.map == MapId::Origins && !definition.debris {
            continue;
        }
        let trigger = game
            .environment
            .triggers
            .iter()
            .find(|t| match &interaction.source_trigger {
                Some(id) => &t.id == id,
                None => crate::interactions::native_door_connection(
                    &t.source,
                    &game.access.flag_links,
                    connection,
                ),
            })
            .expect("door trigger");
        targets.insert(trigger.source["target"].as_str(), definition);
    }

    for part in game.sites.iter() {
        let Some(&door) = targets.get(part.get("targetname")) else {
            continue;
        };
        let entity = match part.class() {
            "script_model" => part.spawn(&mut commands, &game, &server),
            "script_brushmodel" => {
                let id = format!("brush.native.{}", part.id);
                let Some((entity, _)) = brushes
                    .iter()
                    .find(|(_, b)| b.id == id && b.visual_meshes > 0)
                else {
                    continue;
                };
                // Brush visuals belong to the level and survive a session restart.
                commands.entity(entity).insert(part.pose);
                entity
            }
            _ => continue,
        };
        let end = if door.debris {
            let target = part.get("script_linkto");
            game.sites
                .iter()
                .find(|s| s.class() == "script_struct" && s.get("script_linkname") == target)
                .expect("debris destination")
                .pose
        } else {
            part.door_end()
        };
        let delay = part
            .fields
            .get("script_delay")
            .map_or(0., |s| s.parse().expect("door delay"));
        commands.entity(entity).insert(DoorProp::new(
            door,
            part.pose,
            end,
            delay,
            part.fields.get("script_sound").cloned(),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn door_targets_use_absolute_angles_and_world_space_offsets() {
        let part = Site {
            id: 0,
            pose: Transform::from_xyz(3., 0., 5.)
                .with_rotation(Quat::from_rotation_y(std::f32::consts::PI)),
            fields: [
                ("script_angles".into(), "0 296.2 0".into()),
                ("script_vector".into(), "0 50 33".into()),
            ]
            .into(),
            collider: None,
        };
        let end = part.door_end();
        let halfway = part.pose.rotation.slerp(end.rotation, 0.5);
        assert!(halfway.angle_between(Quat::from_rotation_y(238.1_f32.to_radians())) < 0.001);
        assert!(
            end.translation
                .abs_diff_eq(Vec3::new(3., 33. * INCH, 5. - 50. * INCH), 1e-5)
        );
    }
}
