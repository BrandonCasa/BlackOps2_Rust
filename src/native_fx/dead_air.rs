//! Station workshop ammunition. Assemble the variants once at catalog load
//! so the normal shot, emitter, light and refraction passes own their lifetime.
use super::*;
use crate::weapons::dead_air::{
    BROADSIDE, CORONA, CUTLASS, HARPOON, LEVIATHAN, MAYDAY, MORSE, RIPTIDE, SOLAR_FLARE,
    WHITEWATER, accent,
};

const IMPACT: &str = "dead_air/corona";
const OVERLOAD: &str = "dead_air/solar_flare";
const GAS: &str = "weapon/muzzleflashes/fx_muz_md_gas_flash_1p";
const BUCK: &str = "weapon/muzzleflashes/fx_muz_lg_gas_flash_buck_1p";
const FIRE: &str = "weapon/zmb_staff/fx_zmb_staff_fire_impact";
const SHOCK: &str = "maps/zombie_tomb/fx_tomb_perk_one_inch_punch_impact_fire";
const BEACON: &str = "maps/zombie_tomb/fx_tomb_beacon_glow_ring";

// Match a source layer by material, never by its export order. In particular
// the deck strips BSP decals before these elements are assembled.
fn layer(catalog: &Catalog, source: &str, material: &str) -> Result<Element, String> {
    catalog
        .effects
        .get(source)
        .and_then(|fx| {
            fx.elements.iter().find(|e| {
                e.spawn_sound.is_none()
                    && e.visuals.iter().flatten().any(|v| {
                        v.material
                            .as_deref()
                            .is_some_and(|m| m.trim_start_matches(',') == material)
                    })
            })
        })
        .cloned()
        .ok_or_else(|| format!("Missing Dead Air FX layer {material} in {source}"))
}

fn fixed(base: f32) -> Range {
    Range {
        base,
        amplitude: 0.,
    }
}

fn burst(elements: Vec<Element>) -> SourceEffect {
    SourceEffect {
        flags: 0,
        elements,
        looping_count: 0,
        looping_life_ms: 0.,
        // Each layer has a finite count. Retire when its last particle dies.
        non_looping_life_ms: 0.,
    }
}

// Source colour tracks interpolate between two endpoints, whereas their
// size tracks store an offset about the base. Keep both ends of each key
// coherent when shaping a new envelope.
fn key(radius: f32, rgb: Vec3, alpha: f32) -> VisualSample {
    let base = VisualState {
        color_rgba8: rgb.extend(alpha).to_array(),
        rotation_total: 0.,
        size: [radius; 2],
        scale: 1.,
    };
    VisualSample {
        amplitude: VisualState {
            size: [0.; 2],
            scale: 0.,
            ..base.clone()
        },
        base,
    }
}

pub(super) fn install(catalog: &mut Catalog) -> Result<(), String> {
    let incandescent = layer(catalog, GAS, "gfx_fxt_light_incandescent")?;
    let sparks = layer(catalog, BUCK, "gfx_fxt_spark_single")?;

    // Keep the receiver's shader, draw cadence and projectile speed. The
    // long rifle leaves a cooling vapour wake, the pistol a corkscrew bolt.
    // Beam and port dimensions follow the native records in inches.
    for (base, upgrade, tracer, length, width, port, count) in [
        (RIPTIDE, WHITEWATER, "smg", 38., 1.05, 8., 2),
        (CUTLASS, BROADSIDE, "shotgun", 29., 0.82, 14., 6),
        (MORSE, MAYDAY, "assaultrifle", 62., 1.45, 10., 3),
        (HARPOON, LEVIATHAN, "ballista_tracer", 4000., 2.65, 15., 5),
        (CORONA, SOLAR_FLARE, "pistol", 285., 2.45, 18., 7),
    ] {
        for id in [base, upgrade] {
            let color = accent(id).expect("workshop finish").to_srgba();
            let tint = Vec3::new(color.red, color.green, color.blue);
            let hot = tint.lerp(Vec3::ONE, 0.66);
            let gain = if id == upgrade { 1.2 } else { 1. };
            let mut beam = catalog
                .tracers
                .get(tracer)
                .ok_or_else(|| format!("Missing Dead Air tracer {tracer}"))?
                .clone();
            beam.beam_width = width * gain;
            beam.beam_length = length;
            beam.colors = [
                tint.extend(0.),
                tint.extend(0.38),
                tint.extend(0.84),
                hot.extend(1.),
                hot.extend(0.),
            ]
            .map(|color| color.to_array());
            if base == HARPOON {
                beam.fade_time = 0.76;
                beam.fade_scale = 0.27;
                for color in &mut beam.colors {
                    color[3] *= 0.46;
                }
            } else if base == CORONA {
                beam.screw_radius = 1.42 * gain;
                beam.screw_distance = 23.;
                beam.speed = 3400.;
            }
            catalog.tracers.insert(id.into(), beam);

            let mut flare = incandescent.clone();
            flare.life_ms = fixed(55.);
            let scale = port * gain;
            flare.visual_samples = vec![
                key(scale * 0.57, hot * 148., 255.),
                key(scale, tint * 107., 215.),
                key(scale * 1.28, tint * 12., 0.),
            ];
            let mut spray = sparks.clone();
            spray.spawn = Spawn::Once {
                count: fixed(count as f32),
            };
            spray.life_ms = Range {
                base: 64.,
                amplitude: 48.,
            };
            for sample in &mut spray.visual_samples {
                sample.base.color_rgba8 = (hot * 255.).extend(255.).to_array();
                sample.amplitude.color_rgba8 = (tint * 255.).extend(232.).to_array();
            }
            catalog.effects.insert(id.into(), burst(vec![flare, spray]));
        }
    }

    for (id, name) in [(CORONA, IMPACT), (SOLAR_FLARE, OVERLOAD)] {
        let color = accent(id).expect("Corona finish").to_srgba();
        let tint = Vec3::new(color.red, color.green, color.blue) * 255.;
        let white = tint.lerp(Vec3::splat(255.), 0.76);
        let mut flash = layer(catalog, FIRE, "gfx_fxt_exp_fire_z200")?;
        flash.spawn = Spawn::Once { count: fixed(1.) };
        let mut embers = layer(catalog, FIRE, "gfx_fxt_spark_anim_blink")?;
        embers.delay_ms = fixed(12.);
        let flame = layer(catalog, FIRE, "gfx_fxt_fire_anim_flicker_1_add_z10")?;
        let mut wave = layer(catalog, BEACON, "gfx_fxt_fx_emp_ring_wave")?;
        wave.spawn = Spawn::Once { count: fixed(1.) };
        wave.origin = [fixed(0.); 3];
        wave.angles = [fixed(0.); 3];
        wave.velocity_samples.clear();
        wave.life_ms = fixed(280.);
        wave.visual_samples = vec![
            key(5., white, 192.),
            key(47., tint, 144.),
            key(76., tint, 78.),
            key(93., tint, 28.),
            key(100., tint, 0.),
        ];
        let mut heat = layer(catalog, SHOCK, "gfx_fxt_fx_distortion_ring_heavy")?;
        // Keep the refraction sampler clear of the eye on point-blank hits.
        heat.spawn_range = Range {
            base: 96.,
            amplitude: 1904.,
        };
        heat.origin = [fixed(0.); 3];
        heat.visual_samples.reverse();
        let mut light = catalog.effects[GAS]
            .elements
            .iter()
            .find(|e| e.kind == 8)
            .ok_or("Missing muzzle omni light")?
            .clone();
        light.origin = [fixed(0.); 3];
        light.life_ms = fixed(180.);
        light.visual_samples = vec![
            key(172., white, 255.),
            key(124., tint, 180.),
            key(0., tint, 0.),
        ];
        let mut elements = vec![flash, flame, embers, heat, light];
        if id == SOLAR_FLARE {
            let mut echo = wave.clone();
            echo.delay_ms = fixed(80.);
            echo.life_ms = fixed(185.);
            elements.push(echo);
        }
        elements.push(wave);
        catalog.effects.insert(name.into(), burst(elements));
    }
    Ok(())
}

pub(crate) fn corona(
    commands: &mut Commands,
    center: Vec3,
    outward: Vec3,
    upgraded: bool,
    radius: f32,
) {
    // The ring reaches 100 source inches. Its edge and the damage falloff
    // share a radius even when balancing the upgraded round.
    emit(
        commands,
        if upgraded { OVERLOAD } else { IMPACT },
        Transform::from_translation(center)
            .with_rotation(Quat::from_rotation_arc(
                Vec3::X,
                outward.try_normalize().unwrap_or(Vec3::Y),
            ))
            .with_scale(Vec3::splat(radius / (100. * 0.0254))),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workshop_pairs_have_independent_native_flash_and_tracer_records() {
        let mut catalog = crate::test_support::FX.clone();
        install(&mut catalog).unwrap();
        for (base, upgrade) in [
            (RIPTIDE, WHITEWATER),
            (CUTLASS, BROADSIDE),
            (MORSE, MAYDAY),
            (HARPOON, LEVIATHAN),
            (CORONA, SOLAR_FLARE),
        ] {
            assert_ne!(
                catalog.tracers[base].colors,
                catalog.tracers[upgrade].colors
            );
            for id in [base, upgrade] {
                let tracer = &catalog.tracers[id];
                assert!(tracer.speed > 0. && tracer.screw_distance > 0.);
                assert!(
                    catalog.effects[id]
                        .elements
                        .iter()
                        .all(|e| e.follows_emitter())
                );
            }
        }
    }

    #[test]
    fn solar_impacts_finish_without_bsp_marks_or_a_second_explosion_sound() {
        let mut catalog = crate::test_support::FX.clone();
        install(&mut catalog).unwrap();
        for (id, waves) in [(IMPACT, 1), (OVERLOAD, 2)] {
            let layers = &catalog.effects[id].elements;
            assert_eq!(layers.iter().filter(|e| e.kind == 2).count(), waves);
            assert!(layers.iter().any(|e| e.kind == 8));
            for layer in layers {
                assert!(!matches!(layer.kind, 10..=12));
                assert!(layer.spawn_sound.is_none());
                assert!(layer.life_ms.base > 0.);
                if let Spawn::Loop { count, .. } = layer.spawn {
                    assert!(count <= 10);
                }
            }
        }
    }
}
