use super::*;
use crate::{
    audio::{Channel, SoundRequest},
    presentation::PresentationAnimation,
    weapons::WeaponSignal,
};
use bevy::audio::{AudioPlayer, PlaybackSettings, Volume};

pub(super) fn install(app: &mut App) {
    app.add_systems(Update, (play.after(PresentationAnimation), cleanup));
}

#[derive(Component, Clone, Copy)]
struct LastCue {
    weapon: u64,
    points: u32,
    health: u32,
}

#[derive(Component)]
struct LastAttack(f32);

#[derive(Component)]
struct OneShot(f32);

struct Mix<'a> {
    game: &'a GameDefinition,
    server: &'a AssetServer,
    listener: Vec3,
    volume: f32,
}

impl Mix<'_> {
    fn play(&self, commands: &mut Commands, key: &str, at: Vec3) {
        let name = self
            .game
            .audio
            .bindings
            .get(key)
            .map_or(key, String::as_str);
        let Some(alias) = self.game.audio.aliases.get(name) else {
            return;
        };
        let Some(source) = alias.native.iter().find_map(|layer| {
            if !matches!(layer.channel, Channel::Effects) {
                return None;
            }
            let source = self.game.content.sounds.get(layer.sound_index?)?;
            (!source.looping).then_some(source)
        }) else {
            return;
        };
        let distance = self.listener.distance(at);
        let gain = self.volume * source.volume / (1. + distance * 0.16);
        if gain < 0.0001 || source.distance > 0. && distance > source.distance {
            return;
        }
        commands.spawn((
            AudioPlayer::new(self.server.load(source.path.clone())),
            PlaybackSettings::DESPAWN.with_volume(Volume::Linear(gain.min(1.))),
            OneShot(8.),
        ));
    }
}

fn play(
    mut commands: Commands,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    controls: Res<ControlSettings>,
    client: Option<Res<Client>>,
    mut players: Query<(
        Entity,
        &Survivor,
        &Transform,
        &Vitality,
        Option<&mut LastCue>,
    )>,
    mut walkers: Query<(Entity, &Walker, &Transform, Option<&mut LastAttack>)>,
    requests: Query<Entity, Added<SoundRequest>>,
) {
    // The shared first-person rigs also emit solo-only equip requests. This
    // session plays authoritative weapon state changes directly.
    for entity in &requests {
        commands.entity(entity).despawn();
    }
    let local = local_slot(client.as_deref());
    let Some(listener) = players
        .iter()
        .find(|(_, s, ..)| Some(s.id) == local)
        .map(|(_, _, pose, ..)| pose.translation)
    else {
        return;
    };
    let mix = Mix {
        game: &game,
        server: &server,
        listener,
        volume: controls.audio.master * controls.audio.effects,
    };
    for (entity, s, pose, life, previous) in &mut players {
        let cue = LastCue {
            weapon: s.inventory.sequence,
            points: s.points,
            health: life.current().unwrap_or_default(),
        };
        let Some(mut previous) = previous else {
            commands.entity(entity).insert(cue);
            continue;
        };
        let at = pose.translation;
        if cue.health < previous.health {
            mix.play(&mut commands, "evt_player_swiped", at);
        }
        if cue.points < previous.points {
            mix.play(&mut commands, "zmb_cha_ching", at);
        }
        if cue.weapon != previous.weapon
            && let Some(gun) = s.inventory.active()
        {
            let event = match s.inventory.signal {
                WeaponSignal::Fire => "shot",
                WeaponSignal::DryFire => "dry_fire",
                WeaponSignal::Equip | WeaponSignal::FirstEquip | WeaponSignal::QuickEquip => {
                    "equip"
                }
                WeaponSignal::Unequip => "unequip",
                WeaponSignal::Reload | WeaponSignal::ReloadEmpty | WeaponSignal::ReloadStart => {
                    mix.play(&mut commands, "fly_gear_reload_plr", at);
                    ""
                }
                WeaponSignal::Melee => {
                    mix.play(&mut commands, "zmb_attack_whoosh", at);
                    ""
                }
                _ => "",
            };
            if !event.is_empty() {
                mix.play(&mut commands, &format!("{}.{event}", gun.definition.0), at);
            }
        }
        *previous = cue;
    }
    for (entity, walker, pose, previous) in &mut walkers {
        if let Some(mut previous) = previous {
            if walker.attack > previous.0 {
                mix.play(&mut commands, "zmb_zombie_vocals_attack", pose.translation);
            }
            previous.0 = walker.attack;
        } else {
            commands.entity(entity).insert(LastAttack(walker.attack));
        }
    }
}

fn cleanup(mut commands: Commands, time: Res<Time>, mut active: Query<(Entity, &mut OneShot)>) {
    // PlaybackSettings::DESPAWN requires a working audio device.
    for (entity, mut effect) in &mut active {
        effect.0 -= time.delta_secs();
        if effect.0 <= 0. {
            commands.entity(entity).try_despawn();
        }
    }
}
