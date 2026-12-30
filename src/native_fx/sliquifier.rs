//! Die Rise has the liquid splash on the equipment bolt, but the fast player
//! round only specifies a model and a flight sound.
use super::*;

const SPRAY: &str = "sliquifier/flight_spray";
const FUMES: &str = "weapon/liquifier/fx_liquifier_goo_splat_fumes";
const SIZZLE: &str = "weapon/liquifier/fx_liquifier_goo_sizzle";
const FLESH_SPLASH: &str = "weapon/liquifier/fx_liquifier_goo_explo_bounce";

pub(crate) fn bind(mut game: ResMut<GameDefinition>, mut catalog: ResMut<Catalog>) {
    let splash = game
        .content
        .weapons
        .iter()
        .find(|weapon| weapon.id.0 == "weapon.slip_bolt_zm")
        .and_then(|weapon| weapon.mechanics.projectile_effect.clone())
        .filter(|name| catalog.contains(name));
    let spray = catalog
        .effects
        .get(FUMES)
        .and_then(|source| {
            source.elements.iter().find(|e| {
                e.kind == 0
                    && e.visual_samples.len() >= 2
                    && e.visuals
                        .iter()
                        .flatten()
                        .any(|v| v.material.as_deref() == Some("gfx_fxt_env_water_droplets_add"))
            })
        })
        .map(flight_spray);
    if let Some(spray) = spray {
        catalog.effects.insert(SPRAY.into(), spray);
    }
    for weapon in &mut game.content.weapons {
        if matches!(
            weapon.id.0.as_str(),
            "weapon.slipgun_zm" | "weapon.slipgun_upgraded_zm"
        ) {
            if weapon.mechanics.projectile_trail.is_none() && catalog.contains(SPRAY) {
                weapon.mechanics.projectile_trail = Some(SPRAY.into());
            }
            if weapon.mechanics.projectile_effect.is_none() {
                weapon.mechanics.projectile_effect.clone_from(&splash);
            }
            // The victim already emits the full body burst. A second smoke
            // cloud at the entry wound would obscure nearby chain victims.
            if weapon.effects.projectile_flesh.is_none() && catalog.contains(FLESH_SPLASH) {
                weapon.effects.projectile_flesh = Some(FLESH_SPLASH.into());
            }
        }
    }

    // Staggered victims can outlive the original 1.2 s emission window.
    // Their mark now owns the stop time, preserving each layer's cadence.
    if let Some(effect) = catalog.effects.get_mut(SIZZLE) {
        effect.looping_life_ms = 0.;
        for element in effect.elements.iter_mut().take(effect.looping_count) {
            if let Spawn::Loop { count, .. } = &mut element.spawn {
                *count = u32::MAX;
            }
        }
    }
}

fn flight_spray(source: &Element) -> SourceEffect {
    // Visual tuning for a 6400 in/s bolt. A little over four frames at
    // 60 Hz keeps a short flight visible even if it ended before rendering.
    let mut drop = source.clone();
    let zero = Range {
        base: 0.,
        amplitude: 0.,
    };
    drop.sprite_spacing = Some(10.);
    drop.spawn = Spawn::Loop {
        count: u32::MAX,
        interval_ms: 1,
    };
    drop.delay_ms = zero;
    drop.life_ms = Range {
        base: 70.,
        amplitude: 20.,
    };
    drop.spawn_range = zero;
    drop.fade_out_range = Range {
        base: 6.,
        amplitude: 18.,
    };
    drop.origin = [
        zero,
        Range {
            base: -1.,
            amplitude: 2.,
        },
        Range {
            base: -1.,
            amplitude: 2.,
        },
    ];
    let last = (drop.visual_samples.len() - 1) as f32;
    for (i, sample) in drop.visual_samples.iter_mut().enumerate() {
        let t = i as f32 / last;
        let alpha = 255. * (1. - t).powi(2);
        sample.base.color_rgba8[3] = alpha;
        sample.amplitude.color_rgba8[3] = alpha;
        sample.base.size = [4. + 2. * t; 2];
        sample.amplitude.size = [1.; 2];
    }
    SourceEffect {
        flags: 0,
        elements: vec![drop],
        looping_count: 1,
        looping_life_ms: 0.,
        non_looping_life_ms: 0.,
    }
}

pub(crate) fn sizzle(commands: &mut Commands, owner: Entity, joint: Option<Entity>) -> Entity {
    match joint {
        Some(spine) => super::combat::attach_to_joint(commands, SIZZLE, spine),
        None => attach(commands, SIZZLE, owner, Transform::IDENTITY),
    }
}

pub(crate) fn burst(commands: &mut Commands, center: Vec3) -> Entity {
    // The physics transform already tracks the body center, including crawlers.
    emit(
        commands,
        "weapon/liquifier/fx_liquifier_goo_explo",
        Transform::from_translation(center),
    )
}

#[cfg(feature = "dev-tools")]
pub(crate) fn flight(world: &mut World) -> serde_json::Value {
    use serde_json::json;

    let mut drops = world.query::<(&Owned, &Particle, &Transform, &NativeEffectDraw)>();
    let mut emitters = world.query::<(Entity, &Emitter, &AttachedSource)>();
    let shots = emitters
        .iter(world)
        .filter_map(|(id, emitter, source)| {
            if emitter.name != SPRAY {
                return None;
            }
            let projectile = match *source {
                AttachedSource::Moving(entity)
                    if world
                        .get::<crate::projectiles::WeaponProjectile>(entity)
                        .is_some() =>
                {
                    Some(entity)
                }
                _ => None,
            };
            let bolt = projectile.and_then(|entity| world.get::<Transform>(entity));
            let points = drops
                .iter(world)
                .filter(|(owner, particle, _, draw)| {
                    owner.0 == id && particle.visible && draw.index_count > 0
                })
                .map(|(_, _, pose, _)| pose.translation.to_array())
                .collect::<Vec<_>>();
            Some(json!({
                "trail": id.to_bits(),
                "projectile": projectile.map(|e| e.to_bits()),
                "bolt": bolt.map(|pose| pose.translation.to_array()),
                "tip": emitter.previous.map(|pose| pose.translation.to_array()),
                "droplets": points,
            }))
        })
        .collect::<Vec<_>>();
    json!(shots)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    #[test]
    fn a_subframe_bolt_leaves_a_spaced_spray_and_the_payload_splash() {
        // Use the same droplet material from the repository's small FX fixture.
        let mut catalog = crate::test_support::FX.clone();
        let mut source = catalog.effects["maps/zombie_tomb/fx_tomb_mech_jump_landing"].clone();
        source.elements.retain(|e| {
            e.kind == 0
                && e.visuals
                    .iter()
                    .flatten()
                    .any(|v| v.material.as_deref() == Some("gfx_fxt_env_water_droplets_add"))
        });
        assert_eq!(source.elements.len(), 1);
        source.elements[0].spawn = Spawn::Loop {
            interval_ms: 400,
            count: 4,
        };
        source.looping_count = 1;
        source.looping_life_ms = 1200.;
        catalog.effects.insert(SIZZLE.into(), source.clone());
        catalog.effects.insert(FLESH_SPLASH.into(), source.clone());
        catalog.effects.insert(FUMES.into(), source);
        let mut game = crate::test_support::GAME.clone();
        let round = |id: &str| {
            let mut w = crate::test_support::weapon("weapon.dsr50_upgraded_zm").clone();
            w.id.0 = id.into();
            w.mechanics.projectile_speed = 162.56;
            w.mechanics.projectile_trail = None;
            w.mechanics.projectile_effect = None;
            w
        };
        let mut bolt = round("weapon.slip_bolt_zm");
        bolt.mechanics.projectile_effect = Some(FUMES.into());
        game.content.weapons = vec![
            round("weapon.slipgun_zm"),
            round("weapon.slipgun_upgraded_zm"),
            bolt,
            round("weapon.other"),
        ];
        let mut world = World::new();
        world.insert_resource(game);
        world.insert_resource(catalog);
        world.run_system_once(bind).unwrap();
        let weapons = &world.resource::<GameDefinition>().content.weapons;
        for w in &weapons[..2] {
            assert_eq!(w.mechanics.projectile_trail.as_deref(), Some(SPRAY));
            assert_eq!(w.mechanics.projectile_effect.as_deref(), Some(FUMES));
            assert_eq!(w.effects.projectile_flesh.as_deref(), Some(FLESH_SPLASH));
            assert_eq!(w.mechanics.projectile_speed, 162.56);
        }
        assert!(
            weapons[2..]
                .iter()
                .all(|w| w.mechanics.projectile_trail.is_none())
        );
        assert!(weapons[3].mechanics.projectile_effect.is_none());
        let catalog = world.resource::<Catalog>();
        let spray = &catalog.effects[SPRAY];
        let drop = &spray.elements[0];
        let mut emitter = Emitter {
            previous: Some(Transform::IDENTITY),
            ..default()
        };
        let dt = 1000. / 60.;
        emitter.advance(dt);
        emitter.initialize(spray, catalog, dt, false);
        let mut births = Vec::new();
        // At 6400 in/s even a 36-inch shot is over before this frame.
        schedule_element(
            &mut emitter,
            spray,
            drop,
            0,
            Transform::from_xyz(36. * 0.0254, 0., 0.),
            dt,
            catalog,
            true,
            &mut births,
        );
        assert_eq!(births.len(), 4);
        for (time, inches) in births.iter().zip([10., 20., 30., 36.]) {
            assert!((time / dt * 36. - inches).abs() < 1e-4);
        }
        assert!(drop.life_ms.base > dt as f32);
        assert!(drop.visual_samples[0].base.color_rgba8[3] > 0.);
        assert_eq!(drop.visual_samples.last().unwrap().base.color_rgba8[3], 0.);
        assert!(catalog.effects[FUMES].elements[0].sprite_spacing.is_none());

        let effect = &catalog.effects[SIZZLE];
        let mut emitter = Emitter::default();
        emitter.initialize(effect, catalog, 0., false);
        emitter.advance(1600.);
        births.clear();
        schedule_element(
            &mut emitter,
            effect,
            &effect.elements[0],
            0,
            Transform::IDENTITY,
            16.,
            catalog,
            false,
            &mut births,
        );
        assert_eq!(births.last(), Some(&1600.));
        assert!(!emitter.finished(effect));
    }

    #[test]
    fn chains_follow_the_spine_at_world_scale_or_the_body_center_until_stopped() {
        let mut world = World::new();
        let center = Vec3::new(34.4, 87.13, -38.93);
        let body = world.spawn(Transform::from_translation(center)).id();
        let joint = world.spawn_empty().id();
        let aura = sizzle(&mut world.commands(), body, Some(joint));
        let fallback = sizzle(&mut world.commands(), body, None);
        let explosion = burst(&mut world.commands(), center);
        world.flush();
        assert_eq!(world.get::<ChildOf>(aura).unwrap().parent(), joint);
        let frame = crate::rendering::world::source_frame()
            * world.get::<Transform>(aura).unwrap().to_matrix();
        assert!(frame.abs_diff_eq(Mat4::IDENTITY, 1e-5));
        assert_eq!(world.get::<ChildOf>(fallback).unwrap().parent(), body);
        assert_eq!(
            *world.get::<Transform>(fallback).unwrap(),
            Transform::IDENTITY
        );
        assert_eq!(
            world.get::<Transform>(explosion).unwrap().translation,
            center
        );
        assert!(world.get::<ChildOf>(explosion).is_none());
        stop(&mut world.commands(), aura);
        world.flush();
        assert!(world.get::<Stopped>(aura).is_some());
        assert!(world.get::<Stopped>(fallback).is_none());
    }
}
