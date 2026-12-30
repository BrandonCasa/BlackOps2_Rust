//! A charged Fire hit can erase the actor outright. The origin is the
//! collision body's center, including on an actor whose rig never loaded.
use super::*;

pub(super) const NAME: &str = "staff/fire_body_ash";
const SACRIFICE: &str = "maps/zombie_tomb/fx_tomb_puzzle_fire_exp_ash";
const SOUND: &str = "zmb_squest_fire_zombie_ash";

#[cfg(feature = "dev-tools")]
#[derive(Component)]
pub(super) struct AshTarget(pub(super) Entity);

pub(super) fn bind(mut catalog: ResMut<Catalog>) {
    if catalog.contains(NAME) {
        return;
    }
    let Some(source) = catalog.effects.get(SACRIFICE) else {
        return;
    };
    // Keep only a brief flaring core, embers, airborne ash and smoke. The
    // puzzle's falling flesh, prolonged cloud, and layered sound stay there.
    let elements: Vec<_> = source
        .elements
        .iter()
        .skip(source.looping_count)
        .filter_map(|element| {
            let material = element
                .visuals
                .iter()
                .flatten()
                .find_map(|v| v.material.as_deref())?
                .trim_start_matches(',');
            if !matches!(
                material,
                "gfx_fxt_exp_fire"
                    | "gfx_fxt_exp_ember_omni"
                    | "gfx_fxt_spark_anim_blink"
                    | "gfx_fxt_smk_gen_z20"
                    | "gfx_fxt_debris_clump"
            ) {
                return None;
            }
            let mut e = element.clone();
            // Original core starts 33 inches above the floor. Recenter around
            // the victim, keeping the lowest debris near a crawler's torso.
            e.origin[2].base = (e.origin[2].base - 33.).max(-10.);
            e.spawn_sound = None;
            if material == "gfx_fxt_debris_clump" {
                // A room-scale sacrifice can emit 15 clumps up to 120 by
                // 175 inches in radius. Keep this response near the body.
                for frame in &mut e.visual_samples {
                    for size in [&mut frame.base.size, &mut frame.amplitude.size] {
                        *size = size.map(|s| s * 0.19);
                    }
                }
            }
            if material == "gfx_fxt_smk_gen_z20" {
                e.spawn = Spawn::Once {
                    count: Range {
                        base: 2.,
                        amplitude: 0.,
                    },
                };
                e.life_ms = Range {
                    base: 900.,
                    amplitude: 500.,
                };
                for frame in &mut e.visual_samples {
                    frame.base.color_rgba8[3] *= 0.5;
                    frame.amplitude.color_rgba8[3] *= 0.5;
                }
            }
            Some(e)
        })
        .collect();
    if elements.is_empty() {
        return;
    }
    let duration = elements
        .iter()
        .map(|e| e.delay_ms.base + e.delay_ms.amplitude + e.life_ms.base + e.life_ms.amplitude)
        .fold(0_f32, f32::max);
    let burst = SourceEffect {
        flags: source.flags,
        looping_count: 0,
        looping_life_ms: 0.,
        non_looping_life_ms: duration,
        elements,
    };
    catalog.effects.insert(NAME.into(), burst);
}

pub(super) fn burst(commands: &mut Commands, _owner: Entity, point: Vec3) {
    let _emitter = emit(commands, NAME, Transform::from_translation(point));
    #[cfg(feature = "dev-tools")]
    commands.entity(_emitter).insert(AshTarget(_owner));
    audio::emit(commands, SOUND, SoundSource::World(point));
}

#[test]
fn ash_replaces_overlapping_fire_once_and_does_not_steal_a_sacrifice() {
    use crate::{audio::SoundRequest, origins::ContentId, rounds::Gait};
    let mut world = World::new();
    world.init_resource::<Time<Virtual>>();
    world.init_resource::<crate::gameplay::Session>();
    world.register_required_components::<Zombie, ActorEffects>();
    world.insert_resource(crate::test_support::FX.clone());
    world.run_system_cached(bind).unwrap();
    let catalog = world.resource::<Catalog>();
    let source = &catalog.effects[SACRIFICE];
    assert!(
        source
            .elements
            .iter()
            .any(|e| e.spawn_sound.as_deref() == Some(SOUND))
    );
    let ash = &catalog.effects[NAME];
    assert_eq!(ash.looping_count, 0);
    assert!(ash.non_looping_life_ms <= 2100.);
    assert!(ash.elements.len() >= 4);
    assert!(
        ash.elements
            .iter()
            .all(|e| e.kind != 7 && e.spawn_sound.is_none())
    );
    assert!(ash.elements.iter().any(|e| e.origin[2].base.abs() <= 1.));
    let clump_limits = |effect: &SourceEffect| {
        effect
            .elements
            .iter()
            .filter(|e| {
                e.visuals.iter().flatten().any(|v| {
                    v.material
                        .as_deref()
                        .is_some_and(|m| m.trim_start_matches(',') == "gfx_fxt_debris_clump")
                })
            })
            .flat_map(|e| &e.visual_samples)
            .map(|f| {
                let base = Vec2::from_array(f.base.size);
                base.max(base + Vec2::from_array(f.amplitude.size))
                    * (2. * crate::assets::SOURCE_UNIT_METERS)
            })
            .fold(Vec2::ZERO, Vec2::max)
    };
    assert!(clump_limits(source).x > 6.);
    let size = clump_limits(ash);
    assert!((1.0..1.2).contains(&size.x) && (1.5..1.75).contains(&size.y));
    let center = Vec3::new(3., 1., -7.);
    let mut spawn = |p: Vec3| {
        let entity = world
            .spawn((
                Zombie::new(p, ContentId("enemy.zombie".into()), Gait::Walk),
                Transform::from_translation(p),
                Visibility::Hidden,
            ))
            .id();
        world.get_mut::<Wounds>(entity).unwrap().burning = 1.;
        entity
    };
    let target = spawn(center);
    let sacrifice = spawn(center + Vec3::X * 7.);
    world.entity_mut(target).insert(FlameIgnited::default());
    world.entity_mut(sacrifice).insert(FireSacrifice);
    world.run_system_cached(update).unwrap();
    let sounds =
        [target, sacrifice].map(|id| world.get::<ActorEffects>(id).unwrap().fire_sound.unwrap());
    for actor in [target, sacrifice] {
        world.get_mut::<Wounds>(actor).unwrap().disintegrate();
    }
    for _ in 0..4 {
        world.run_system_cached(update).unwrap();
    }
    assert!(sounds.iter().all(|&id| world.get_entity(id).is_err()));
    let mut requests = world.query::<&SoundRequest>();
    assert_eq!(requests.iter(&world).count(), 1);
    let mut bursts = world.query::<(Entity, &Emitter, &Transform, Option<&ChildOf>)>();
    let (id, emitter, pose, parent) = bursts.single(&world).unwrap();
    assert_eq!(emitter.name, NAME);
    assert_eq!(pose.translation, center);
    assert!(parent.is_none());
    world.despawn(target);
    assert!(world.get_entity(id).is_ok());
}

#[test]
fn an_extinguished_survivor_loses_the_scorch_tint_and_voice() {
    use crate::{origins::ContentId, rounds::Gait};
    let mut world = World::new();
    world.init_resource::<Time<Virtual>>();
    world.init_resource::<crate::gameplay::Session>();
    world.register_required_components::<Zombie, ActorEffects>();
    let actor = world
        .spawn((
            Zombie::new(Vec3::ZERO, ContentId("enemy.zombie".into()), Gait::Walk),
            Visibility::Inherited,
        ))
        .id();
    let sockets = ["j_spinelower", "j_head"]
        .into_iter()
        .map(|name| (name.to_owned(), world.spawn_empty().id()))
        .collect();
    world.spawn((
        ActorRig::fixture(actor, ContentId("actor.test".into()), sockets),
        ChildOf(actor),
    ));
    world.get_mut::<Wounds>(actor).unwrap().burning = 2.;
    world.run_system_cached(update).unwrap();
    world
        .resource_mut::<Time<Virtual>>()
        .advance_by(std::time::Duration::from_millis(175));
    world.run_system_cached(update).unwrap();
    assert!(world.get::<CueParameters>(actor).unwrap().vectors[3].x > 0.);
    let voice = world
        .get::<ActorEffects>(actor)
        .unwrap()
        .fire_sound
        .unwrap();
    world.get_mut::<Wounds>(actor).unwrap().burning = 0.;
    world.run_system_cached(update).unwrap();
    assert_eq!(
        world.get::<CueParameters>(actor).unwrap().vectors[3],
        Vec4::ZERO
    );
    assert!(world.get_entity(voice).is_err());
    let effects = world.get::<ActorEffects>(actor).unwrap();
    assert!(effects.fire.is_none() && effects.appearance.is_none());
}
