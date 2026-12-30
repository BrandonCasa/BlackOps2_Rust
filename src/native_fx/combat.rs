use super::*;
mod ash;
#[cfg(feature = "dev-tools")]
mod evidence;
use crate::{
    audio::{self, SoundControl, SoundSource},
    combat_effects::Wounds,
    enemies::{ActorRig, Zombie},
    panzer::FlameIgnited,
    presentation::cues::CueParameters,
};
#[cfg(feature = "dev-tools")]
pub(crate) use evidence::inspect;

#[derive(Component, Default)]
#[require(CueParameters)]
struct ActorEffects {
    fire: Option<[Entity; 2]>,
    fire_sound: Option<Entity>,
    ice: Option<Entity>,
    lightning: Option<Entity>,
    appearance: Option<(Appearance, f32)>,
    disintegrated: bool,
}

/// A sacrifice clone owns the later burst, at the puzzle's timing.
#[derive(Component)]
pub(crate) struct FireSacrifice;

#[derive(Clone, Copy)]
enum Appearance {
    Burn(f32),
    Freeze,
    Thaw,
}
impl Appearance {
    fn sample(self, age: f32) -> Option<[f32; 4]> {
        let poll = ((age + 0.000001) / 0.05) as u32;
        let (amount, frozen) = match self {
            Self::Burn(rate) => {
                let index = poll.checked_sub(1)?;
                let steps = (0.25 / rate).floor() as u32 + 1;
                let amount = if index < steps * 4 {
                    if (index / steps).is_multiple_of(2) {
                        0.6 + (index % steps) as f32 * rate
                    } else {
                        0.85 - (index % steps) as f32 * rate
                    }
                } else {
                    0.6 + (index - steps * 4).min((0.4 / rate).floor() as u32) as f32 * rate
                };
                (amount, 0.)
            }
            Self::Freeze => (0.6 + poll.min(30) as f32 * 0.01, 1.),
            Self::Thaw if poll < 9 => (1. - poll as f32 * 0.05, 1.),
            Self::Thaw => (0., 0.),
        };
        Some([amount, frozen, 0., 0.])
    }
}
impl ActorEffects {
    fn stop_flames(&mut self, commands: &mut Commands) {
        if let Some([torso, head]) = self.fire.take() {
            stop(commands, torso);
            stop(commands, head);
        }
    }

    fn stop_fire_sound(&mut self, commands: &mut Commands) {
        if let Some(sound) = self.fire_sound.take() {
            commands.entity(sound).try_despawn();
        }
    }

    fn stop(&mut self, commands: &mut Commands) {
        self.stop_flames(commands);
        self.stop_fire_sound(commands);
        for effect in [self.ice.take(), self.lightning.take()]
            .into_iter()
            .flatten()
        {
            stop(commands, effect);
        }
    }
}

pub(super) fn install(app: &mut App) {
    app.add_systems(
        OnEnter(GameState::StartingSession),
        ash::bind
            .in_set(crate::session::SessionSetup::Prepare)
            .run_if(resource_exists::<Catalog>),
    );
    app.register_required_components::<Zombie, ActorEffects>()
        .add_observer(retire)
        .add_systems(
            Update,
            update
                .before(super::spawn)
                .run_if(in_state(GameState::Playing)),
        );
}

fn retire(
    removed: On<Remove<Zombie>>,
    mut commands: Commands,
    mut actors: Query<(&mut ActorEffects, &mut CueParameters)>,
) {
    if let Ok((mut effects, mut inputs)) = actors.get_mut(removed.entity) {
        effects.stop(&mut commands);
        inputs.vectors[3] = Vec4::ZERO;
        commands.entity(removed.entity).try_remove::<ActorEffects>();
    }
}

pub(super) fn attach_to_joint(commands: &mut Commands, effect: &str, socket: Entity) -> Entity {
    // A joint is still in Z-up inches beneath the normalized actor root.
    // FX offsets and particle dimensions are already converted to Y-up metres.
    let offset = Transform::from_matrix(crate::rendering::world::source_frame().inverse());
    attach(commands, effect, socket, offset)
}

fn update(
    mut commands: Commands,
    time: Res<Time<Virtual>>,
    mut session: ResMut<crate::gameplay::Session>,
    mut actors: Query<
        (
            Entity,
            Option<&Children>,
            &Wounds,
            &Visibility,
            Has<FlameIgnited>,
            &mut ActorEffects,
            &mut CueParameters,
        ),
        Without<crate::panzer::Panzer>,
    >,
    rigs: Query<&ActorRig>,
    poses: Query<(&Transform, Has<FireSacrifice>)>,
    catalog: Option<Res<Catalog>>,
    mut controls: Query<&mut SoundControl>,
) {
    for (owner, children, wounds, visibility, ignited, mut effects, mut inputs) in &mut actors {
        if wounds.disintegrated {
            if !effects.disintegrated {
                effects.disintegrated = true;
                effects.stop(&mut commands);
                effects.appearance = None;
                inputs
                    .map_unchanged(|cue| &mut cue.vectors[3])
                    .set_if_neq(Vec4::ZERO);
                if let Ok((pose, false)) = poses.get(owner)
                    && catalog.as_deref().is_some_and(|fx| fx.contains(ash::NAME))
                {
                    ash::burst(&mut commands, owner, pose.translation);
                }
            }
            continue;
        }
        if wounds.shattered {
            if let Some(effect) = effects.ice.take() {
                commands.entity(effect).try_despawn();
            }
            effects.stop(&mut commands);
            if *visibility != Visibility::Hidden {
                inputs
                    .map_unchanged(|cue| &mut cue.vectors[3])
                    .set_if_neq(Vec4::new(1., 1., 0., 0.));
            }
            continue;
        }
        if let Some((_, age)) = &mut effects.appearance {
            *age += time.delta_secs();
        }
        let joint = |name| {
            children?
                .iter()
                .find_map(|child| rigs.get(child).ok()?.socket(owner, name))
        };
        if wounds.burning > 0. && effects.fire.is_none() {
            if let (Some(torso), Some(head)) = (joint("j_spinelower"), joint("j_head")) {
                let torso = attach_to_joint(&mut commands, "env/fire/fx_fire_zombie_torso", torso);
                let head = attach_to_joint(&mut commands, "env/fire/fx_fire_zombie_md", head);
                effects.fire = Some([torso, head]);
                let rate = 0.01 + 0.005 * session.fraction();
                effects.appearance = Some((Appearance::Burn(rate), 0.));
            }
        } else if wounds.burning <= 0. && effects.fire.is_some() {
            effects.stop_flames(&mut commands);
            if let Some((Appearance::Burn(_), age)) = effects.appearance {
                effects.appearance = (wounds.frozen > 0.).then_some((Appearance::Freeze, age));
                if effects.appearance.is_none() {
                    inputs
                        .reborrow()
                        .map_unchanged(|cue| &mut cue.vectors[3])
                        .set_if_neq(Vec4::ZERO);
                }
            }
        }
        // Panzer flames can overlap a staff burn, even before the rig is ready.
        // Keep the same voice across handoffs and use the louder active source.
        if ignited || wounds.burning > 0. {
            let volume = if ignited { 1. } else { 0.5 };
            if let Some(sound) = effects.fire_sound {
                if let Ok(control) = controls.get_mut(sound) {
                    control.map_unchanged(|c| &mut c.volume).set_if_neq(volume);
                }
            } else {
                let sound =
                    audio::emit_loop(&mut commands, "zmb_fire_loop", SoundSource::attached(owner));
                commands.entity(sound).insert((
                    ChildOf(owner),
                    SoundControl {
                        volume,
                        ..default()
                    },
                ));
                effects.fire_sound = Some(sound);
            }
        } else if effects.fire_sound.is_some() {
            effects.stop_fire_sound(&mut commands);
        }
        if wounds.frozen > 0. && effects.ice.is_none() {
            if let Some(spine) = joint("j_spine4").or_else(|| joint("j_spineupper")) {
                effects.ice = Some(attach_to_joint(
                    &mut commands,
                    "weapon/zmb_staff/fx_zmb_staff_ice_trail_bolt",
                    spine,
                ));
                audio::emit(
                    &mut commands,
                    "wpn_waterstaff_freeze_zombie",
                    SoundSource::attached(owner),
                );
                effects.appearance = Some((Appearance::Freeze, 0.));
            }
        } else if wounds.frozen <= 0.
            && let Some(effect) = effects.ice.take()
        {
            stop(&mut commands, effect);
            effects.appearance = Some((Appearance::Thaw, 0.));
        }
        if wounds.electrical > 0. && effects.lightning.is_none() {
            if let Some(spine) = joint("j_spineupper") {
                effects.lightning = Some(attach_to_joint(
                    &mut commands,
                    "weapon/zmb_staff/fx_zmb_staff_elec_ug_impact_hit_torso",
                    spine,
                ));
                audio::emit(
                    &mut commands,
                    "wpn_imp_lightningstaff",
                    SoundSource::attached(owner),
                );
            }
        } else if wounds.electrical <= 0.
            && let Some(effect) = effects.lightning.take()
        {
            stop(&mut commands, effect);
        }
        if let Some((appearance, age)) = effects.appearance
            && let Some(value) = appearance.sample(age)
        {
            inputs
                .map_unchanged(|cue| &mut cue.vectors[3])
                .set_if_neq(value.into());
        }
    }
}

#[test]
fn elemental_effects_follow_animated_joints_at_world_scale() {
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
    let mut wounds = world.get_mut::<Wounds>(actor).unwrap();
    wounds.burning = 8.5;
    wounds.frozen = 1.;
    wounds.electrical = 3.;
    let sockets = ["j_spinelower", "j_head", "j_spine4", "j_spineupper"]
        .map(|name| world.spawn(Name::new(name)).id());
    let joints = sockets
        .map(|e| (world.get::<Name>(e).unwrap().to_string(), e))
        .into();
    world.spawn((
        ActorRig::fixture(actor, ContentId("actor.test".into()), joints),
        ChildOf(actor),
    ));
    world.run_system_cached(update).unwrap();
    let effects = world.get::<ActorEffects>(actor).unwrap();
    let [torso, head] = effects.fire.unwrap();
    let active = [
        torso,
        head,
        effects.ice.unwrap(),
        effects.lightning.unwrap(),
    ];
    for (effect, socket) in active.into_iter().zip(sockets) {
        assert_eq!(world.get::<ChildOf>(effect).unwrap().parent(), socket);
        let offset = *world.get::<Transform>(effect).unwrap();
        for angle in [0., 1.2] {
            let expected =
                Transform::from_xyz(4., 1.6, -5.).with_rotation(Quat::from_rotation_y(angle));
            let joint = expected.to_matrix() * crate::rendering::world::source_frame();
            let actual = Transform::from_matrix(joint * offset.to_matrix());
            assert!(actual.translation.abs_diff_eq(expected.translation, 1e-5));
            assert!(actual.rotation.abs_diff_eq(expected.rotation, 1e-5));
            assert!(actual.scale.abs_diff_eq(Vec3::ONE, 1e-5));
        }
    }
}

#[test]
fn panzer_and_staff_burns_share_one_voice_until_both_expire() {
    use crate::{audio::SoundRequest, origins::ContentId, rounds::Gait};
    for staff_first in [false, true] {
        let mut world = World::new();
        world.init_resource::<Time<Virtual>>();
        world.init_resource::<crate::gameplay::Session>();
        world.register_required_components::<Zombie, ActorEffects>();
        world.add_observer(retire);
        let actor = world
            .spawn((
                Zombie::new(Vec3::ZERO, ContentId("enemy.zombie".into()), Gait::Walk),
                Visibility::Inherited,
            ))
            .id();
        // Either source can ignite a zombie before its rig has loaded.
        if staff_first {
            world.get_mut::<Wounds>(actor).unwrap().burning = 8.5;
        } else {
            world.entity_mut(actor).insert(FlameIgnited::default());
        }
        world.run_system_cached(update).unwrap();
        let mut requests = world.query_filtered::<Entity, With<SoundRequest>>();
        let sound = requests.single(&world).unwrap();
        let volume = |world: &World| world.get::<SoundControl>(sound).unwrap().volume;
        assert_eq!(volume(&world), if staff_first { 0.5 } else { 1. });
        // Simulate the mixer accepting the request. Handoffs must not retrigger it.
        world.entity_mut(sound).remove::<SoundRequest>();
        let sockets = ["j_spinelower", "j_head"]
            .into_iter()
            .map(|name| (name.to_owned(), world.spawn_empty().id()))
            .collect();
        world.spawn((
            ActorRig::fixture(actor, ContentId("actor.test".into()), sockets),
            ChildOf(actor),
        ));
        if staff_first {
            world.entity_mut(actor).insert(FlameIgnited::default());
        } else {
            world.get_mut::<Wounds>(actor).unwrap().burning = 8.5;
        }
        world.run_system_cached(update).unwrap();
        assert!(world.get::<ActorEffects>(actor).unwrap().fire.is_some());
        assert_eq!(volume(&world), 1.);
        assert_eq!(requests.iter(&world).count(), 0);
        if staff_first {
            world.get_mut::<Wounds>(actor).unwrap().burning = 0.;
        } else {
            world.entity_mut(actor).remove::<FlameIgnited>();
        }
        world.run_system_cached(update).unwrap();
        assert_eq!(volume(&world), if staff_first { 1. } else { 0.5 });
        assert_eq!(
            world.get::<ActorEffects>(actor).unwrap().fire.is_some(),
            !staff_first
        );
        assert_eq!(requests.iter(&world).count(), 0);
        world.entity_mut(actor).remove::<FlameIgnited>();
        world.get_mut::<Wounds>(actor).unwrap().burning = 0.;
        world.run_system_cached(update).unwrap();
        assert!(world.get_entity(sound).is_err());
        assert_eq!(requests.iter(&world).count(), 0);

        // Retiring the zombie must also stop a new loop before its timer expires.
        world.entity_mut(actor).insert(FlameIgnited::default());
        world.run_system_cached(update).unwrap();
        let restarted = requests.single(&world).unwrap();
        if staff_first {
            world.entity_mut(actor).remove::<Zombie>();
        } else {
            world.despawn(actor);
        }
        world.flush();
        assert!(world.get_entity(restarted).is_err());
    }
}
