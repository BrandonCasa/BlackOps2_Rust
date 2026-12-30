//! Render-side evidence from active emitters and submitted particle geometry.
use super::*;
use serde_json::{Value, json};

pub(crate) fn inspect(world: &mut World) -> Value {
    let mut targets = Vec::new();
    let mut joints = BTreeMap::new();
    for (entity, wounds, effects, inputs, vortex) in world
        .query::<(
            Entity,
            &Wounds,
            &ActorEffects,
            &CueParameters,
            Option<&crate::staff_fields::VortexVictim>,
        )>()
        .iter(world)
    {
        for id in effects
            .fire
            .into_iter()
            .flatten()
            .chain(effects.ice)
            .chain(effects.lightning)
        {
            joints.insert(id, entity);
        }
        targets.push(json!({
            "target": entity.to_bits(),
            "burning": wounds.burning, "frozen": wounds.frozen, "electrical": wounds.electrical,
            "disintegrated": wounds.disintegrated, "shattered": wounds.shattered,
            "wind": vortex.map(|v| v.field).or_else(|| wounds.wind_pull.map(|v| v.field)).map(Entity::to_bits),
            "surface": inputs.vectors[3].to_array(),
        }));
    }
    let fields: Vec<_> = world
        .query::<(Entity, &crate::staff_fields::ElementalField, &Transform)>()
        .iter(world)
        .map(|(entity, field, pose)| {
            json!({
                "id":entity.to_bits(), "owner":field.owner.to_bits(), "weapon":field.weapon.0,
                "position":pose.translation.to_array(), "remaining":field.remaining,
                "loop_voice":field.loop_voice.map(Entity::to_bits),
            })
        })
        .collect();
    let mut emitters = BTreeMap::new();
    for (id, emitter, parent, source, stopped, ash) in world
        .query::<(
            Entity,
            &Emitter,
            Option<&ChildOf>,
            Option<&AttachedSource>,
            Has<Stopped>,
            Option<&ash::AshTarget>,
        )>()
        .iter(world)
    {
        let target = joints.get(&id).or_else(|| ash.map(|a| &a.0));
        if target.is_none() && !emitter.name.starts_with("weapon/zmb_staff/") {
            continue;
        }
        let pose = emitter.previous;
        let socket = parent.and_then(|p| world.get::<Name>(p.parent()));
        let following = match source {
            Some(AttachedSource::Moving(owner)) => Some(owner.to_bits()),
            _ => None,
        };
        emitters.insert(
            id,
            (
                json!({
                    "id":id.to_bits(), "name":emitter.name, "stopped":stopped,
                    "target":target.map(|e| e.to_bits()), "socket":socket.map(Name::as_str),
                    "following":following, "elapsed_ms":emitter.elapsed_ms,
                    "position":pose.map(|p| p.translation.to_array()),
                    "scale":pose.map(|p| p.scale.to_array()),
                }),
                0usize,
                0usize,
                0f32,
            ),
        );
    }
    if !emitters.is_empty() {
        for (owner, particle, pose, draw, visible) in world
            .query::<(
                &Owned,
                &Particle,
                &Transform,
                Option<&NativeEffectDraw>,
                &InheritedVisibility,
            )>()
            .iter(world)
        {
            let Some((_, live, draws, width)) = emitters.get_mut(&owner.0) else {
                continue;
            };
            *live += 1;
            if particle.visible && visible.get() && draw.is_some_and(|d| d.index_count > 0) {
                *draws += 1;
                *width = width.max(pose.scale.x.abs());
            }
        }
    }
    let rows: Vec<_> = emitters
        .into_values()
        .map(|(mut value, live, draws, width)| {
            value["particles"] = json!(live);
            value["draws"] = json!(draws);
            value["max_width"] = json!(width);
            value
        })
        .collect();
    let voices = world
        .query::<(Entity, &audio::PlayingSound, &audio::SemanticPlayback)>()
        .iter(world)
        .filter(|(_, sound, _)| {
            matches!(
                sound.alias.as_str(),
                "wpn_firestaff_grenade_loop"
                    | "wpn_firestaff_proj_loop"
                    | "zmb_fire_loop"
                    | "zmb_squest_fire_zombie_ash"
            )
        })
        .map(|(entity, sound, playback)| {
            let owner = match sound.source {
                SoundSource::Entity { entity, .. } => Some(entity.to_bits()),
                SoundSource::World(_) => None,
            };
            json!({
                "id":entity.to_bits(), "alias":sound.alias, "accepted":playback.accepted,
                "source":owner, "looping":sound.looping, "peak":playback.rendered_peak(),
            })
        })
        .collect::<Vec<_>>();
    // A charged Wind bolt has no trail emitter. The isolated range checks
    // the actual moving collider instead, independently of its presentation.
    let bolts: Vec<_> = world
        .query_filtered::<(Entity, &Transform), With<crate::projectiles::WeaponProjectile>>()
        .iter(world)
        .map(|(id, pose)| json!({"id":id.to_bits(),"position":pose.translation.to_array()}))
        .collect();
    json!({"targets":targets,"fields":fields,"emitters":rows,"fire_voices":voices,"bolts":bolts})
}
