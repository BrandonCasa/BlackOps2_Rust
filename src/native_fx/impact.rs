use bevy::prelude::*;
use serde::Deserialize;

#[cfg_attr(test, derive(Clone))]
#[derive(Deserialize)]
struct Row {
    nonflesh: [Option<String>; 32],
    flesh: [Option<String>; 4],
}

#[cfg_attr(test, derive(Clone))]
#[derive(Deserialize)]
pub(super) struct ImpactEffects {
    #[serde(deserialize_with = "super::table")]
    impact_rows: Box<[Row; 21]>,
    #[serde(deserialize_with = "super::table")]
    impact_directions: Box<[[f32; 3]; 162]>,
}

impl super::Catalog {
    pub(crate) fn impact(&self, impact_type: u32, surface: u8, flags: u32) -> Option<&str> {
        let impact_type = if flags & 8 != 0 { 1 } else { impact_type };
        let exit = usize::from(flags & 4 != 0);
        let row = match impact_type {
            1 => {
                if exit != 0 {
                    1
                } else {
                    usize::from(flags & 8 != 0) * 2
                }
            }
            2 => 3 + exit,
            3 => 7 + exit,
            4 => 9 + exit,
            5 => 5 + exit,
            6 => 11,
            7 | 8 => 12,
            9 => 13,
            10 => 14,
            11 => 15,
            12 => 16,
            13 => 17,
            14 => 19,
            15 => 20,
            _ => return None,
        };
        let row = &self.impacts.impact_rows[row];
        let effect = if surface == 7 {
            &row.flesh[(((flags & 1) * 2) | u32::from(flags & 2 != 0)) as usize]
        } else {
            row.nonflesh.get(usize::from(surface)).unwrap_or_else(|| {
                panic!("Original ImpactFx surface {surface} exceeds its 32 surface entries")
            })
        };
        effect.as_deref().map(|name| name.trim_start_matches(','))
    }

    pub(crate) fn explosion_pose(&self, center: Vec3, normal: Vec3) -> Transform {
        let native_normal = Vec3::new(normal.x, -normal.z, normal.y);
        let mut selected = self.impacts.impact_directions[0];
        let mut best = 0.;
        for direction in self.impacts.impact_directions.iter() {
            let dot = Vec3::from_array(*direction).dot(native_normal);
            if dot > best {
                best = dot;
                selected = *direction;
            }
        }
        let normal = Vec3::from_array(selected);
        let squared = normal * normal;
        let mut least = usize::from(squared.y < squared.x);
        if squared.z < squared[least] {
            least = 2;
        }
        let mut perpendicular = -normal * normal[least];
        perpendicular[least] += 1.;
        let perpendicular = perpendicular.normalize();
        let tangent = perpendicular.cross(normal);
        let convert = |v: Vec3| Vec3::new(v.x, v.z, -v.y);
        let rotation = Mat3::from_cols(convert(normal), convert(perpendicular), -convert(tangent));
        Transform::from_translation(center).with_rotation(Quat::from_mat3(&rotation))
    }

    pub(crate) fn emit_explosion(
        &self,
        commands: &mut Commands,
        impact_type: u32,
        surface: u8,
        explicit_effect: Option<&str>,
        center: Vec3,
        normal: Vec3,
    ) -> [Option<Entity>; 2] {
        let pose = self.explosion_pose(center, normal);
        let impact = self
            .impact(impact_type, surface, 0)
            .filter(|name| *name != "impacts/fx_missing_impact");
        // A direct hit needs both the victim response and the explosive payload.
        let explicit_effect =
            explicit_effect.map(|name| super::sliquifier::surface_splash(name, normal));
        let blast = explicit_effect.or_else(|| {
            if matches!(impact_type, 7..=10) && (surface == 7 || impact.is_none()) {
                self.impact(impact_type, 0, 0)
            } else {
                None
            }
        });
        [impact, blast.filter(|effect| Some(*effect) != impact)]
            .map(|effect| effect.map(|name| super::emit(commands, name, pose)))
    }
}

#[test]
fn impact_rows_and_directions_have_exact_engine_lengths() {
    let row = serde_json::json!({"nonflesh":vec![None::<String>;32],"flesh":[null,null,null,null]});
    for (rows, vectors) in [(21, 162), (20, 162), (22, 162), (21, 161), (21, 163)] {
        let source = serde_json::json!({"impact_rows":vec![&row;rows],"impact_directions":vec![[0.;3];vectors]});
        assert_eq!(
            serde_json::from_value::<ImpactEffects>(source).is_ok(),
            (rows, vectors) == (21, 162)
        );
    }
}
