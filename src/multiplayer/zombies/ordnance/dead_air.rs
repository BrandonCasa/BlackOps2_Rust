//! Resolve elemental contacts once, on the host. A guest can replay even
//! the last arc of a lethal chain after the target has left the snapshot.
use super::*;
use crate::weapons::dead_air::{CORONA, SOLAR_FLARE, relay_chain};

pub(in crate::multiplayer::zombies) struct Hit {
    pub entity: Entity,
    pub walker: u32,
    pub point: Vec3,
    pub region: HitRegion,
    pub amount: u32,
}

impl Ordnance {
    pub(in crate::multiplayer::zombies) fn discharge(
        &mut self,
        source: &Source,
        gun: &WeaponDefinition,
        origin: Vec3,
        contact: Vec3,
        direct: Option<Entity>,
        spatial: &SpatialQuery,
        enemies: &Victims,
    ) -> Vec<Hit> {
        let mut hits = Vec::new();
        let id = gun.id.0.as_str();
        let corona = matches!(id, CORONA | SOLAR_FLARE);
        let chain = relay_chain(id);
        if !corona && chain.is_none() {
            return hits;
        }
        // Co-op walker transforms store feet. Hitboxes and the solo actors
        // both use the body centre. Only static world geometry blocks a hop.
        let visible = |from: Vec3, delta: Vec3| {
            Dir3::new(delta).ok().is_none_or(|dir| {
                spatial
                    .cast_ray(from, dir, delta.length(), true, &solids([]))
                    .is_none()
            })
        };
        let mut from = contact.move_towards(origin, 0.08);
        if corona {
            if contact.distance(origin) >= gun.mechanics.range - 0.001 {
                return hits;
            }
            let outward = (origin - contact).normalize_or(Vec3::Y);
            self.record(Kind::Corona, source, None, from, outward, 0);
            let radius = gun.mechanics.explosion_radius;
            let [inner, outer] = gun.mechanics.explosion_damage.map(|value| value as f32);
            for (entity, walker, pose, _, life) in enemies.iter() {
                let point = pose.translation + BODY;
                let delta = point - from;
                let fraction = delta.length() / radius;
                if fraction < 1. && life.current().is_some() && visible(from, delta) {
                    hits.push(Hit {
                        entity,
                        walker: walker.id,
                        point,
                        region: HitRegion::None,
                        amount: (inner + (outer - inner) * fraction).round() as u32,
                    });
                }
            }
        } else if let Some((jumps, radius, amount)) = chain {
            for _ in 0..jumps {
                let nearest = enemies
                    .iter()
                    .filter_map(|(entity, walker, pose, _, life)| {
                        let point = pose.translation + BODY;
                        let delta = point - from;
                        let distance = delta.length_squared();
                        if Some(entity) == direct
                            || distance > radius * radius
                            || life.current().is_none()
                            || hits.iter().any(|hit| hit.entity == entity)
                            || !visible(from, delta)
                        {
                            return None;
                        }
                        Some((distance, walker.id, entity, point))
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
                let Some((_, walker, entity, point)) = nearest else {
                    break;
                };
                self.record(Kind::Arc, source, Some(walker), from, point, 7);
                hits.push(Hit {
                    entity,
                    walker,
                    point,
                    region: HitRegion::None,
                    amount,
                });
                from = point;
            }
        }
        hits
    }
}
