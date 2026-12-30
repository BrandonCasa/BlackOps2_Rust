use super::*;
use crate::{
    audio::{Channel, SoundRequest},
    presentation::PresentationAnimation,
    weapons::{WeaponAction, WeaponInventory, WeaponSignal},
};
use bevy::audio::{AudioPlayer, PlaybackSettings, Volume};

pub(super) fn install(app: &mut App) {
    app.add_systems(Update, (play.after(PresentationAnimation), cleanup));
}

#[derive(Component, Clone, Copy)]
struct LastCue {
    weapon: WeaponCues,
    points: u32,
    health: u32,
}

#[derive(Clone, Copy)]
struct WeaponCues {
    right: (u64, WeaponSignal),
    left: Option<(u64, WeaponSignal)>,
}

impl WeaponCues {
    fn capture(inventory: &WeaponInventory) -> Self {
        let hand = |left| (inventory.hand_sequence(left), inventory.hand_signal(left));
        // Both rigs mirror a shared equip, swap or melee action. Only ready
        // pistols have independent trigger and reload clocks.
        Self {
            right: hand(false),
            left: (inventory.dual_wielding() && inventory.action == WeaponAction::Ready)
                .then(|| hand(true)),
        }
    }

    fn play_changes(
        self,
        previous: Self,
        inventory: &WeaponInventory,
        game: &GameDefinition,
        mut play: impl FnMut(&str),
    ) {
        let Some(gun) = inventory.active() else {
            return;
        };
        let mut emit = |id: &str, signal| {
            let event = match signal {
                WeaponSignal::Fire => "shot",
                WeaponSignal::DryFire => "dry_fire",
                WeaponSignal::Equip | WeaponSignal::FirstEquip | WeaponSignal::QuickEquip => {
                    "equip"
                }
                WeaponSignal::Unequip => "unequip",
                WeaponSignal::Reload | WeaponSignal::ReloadEmpty | WeaponSignal::ReloadStart => {
                    return play("fly_gear_reload_plr");
                }
                WeaponSignal::Melee => return play("zmb_attack_whoosh"),
                _ => return,
            };
            play(&format!("{id}.{event}"));
        };
        if self.right != previous.right {
            emit(&gun.definition.0, self.right.1);
        }
        if self.left != previous.left
            && let Some((_, signal)) = self.left
            && let Some(partner) = game
                .content
                .weapon(&gun.definition)
                .and_then(|w| w.dual_weapon.as_ref())
        {
            emit(&partner.0, signal);
        }
    }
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
            weapon: WeaponCues::capture(&s.inventory),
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
        cue.weapon
            .play_changes(previous.weapon, &s.inventory, &game, |key| {
                mix.play(&mut commands, key, at);
            });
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

#[test]
fn replicated_pistols_play_each_new_hand_cue_once() {
    use crate::weapons::WeaponIntent;

    let game = crate::test_support::armed_game();
    let weapons = &game.content.weapons;
    let gun = game.content.weapon_named("weapon.fivesevendw_zm").unwrap();
    let mut authority = WeaponInventory::temporary(gun, 2);
    let mut replica = authority.clone();
    let mut previous = WeaponCues::capture(&replica);
    let mut receive = |authority: &WeaponInventory| {
        let bytes = serde_json::to_vec(&authority.playback()).unwrap();
        replica.apply_playback(serde_json::from_slice(&bytes).unwrap());
        let cues = WeaponCues::capture(&replica);
        let mut keys = Vec::new();
        cues.play_changes(previous, &replica, &game, |key| keys.push(key.to_owned()));
        previous = cues;
        keys
    };
    let right = WeaponIntent {
        pressed: true,
        ..default()
    };
    let left = WeaponIntent {
        secondary_pressed: true,
        ..default()
    };
    let both = WeaponIntent {
        pressed: true,
        ..left
    };
    let reload = WeaponIntent {
        reload: true,
        ..default()
    };
    let right_shot = "weapon.fivesevendw_zm.shot";
    let left_shot = "weapon.fivesevenlh_zm.shot";

    authority.tick(0., right, weapons);
    assert_eq!(receive(&authority), [right_shot]);
    authority.tick(gun.fire_interval, left, weapons);
    assert_eq!(receive(&authority), [left_shot]);
    assert!(receive(&authority).is_empty());

    // The right pistol can start reloading while the left is still firing.
    authority.tick(0.01, reload, weapons);
    assert_eq!(receive(&authority), ["fly_gear_reload_plr"]);
    authority.tick(gun.fire_interval, default(), weapons);
    assert_eq!(receive(&authority), ["fly_gear_reload_plr"]);
    authority.tick(10., default(), weapons);
    assert!(receive(&authority).is_empty());

    // Snapshots can skip the idle frame between consecutive volleys.
    for _ in 0..2 {
        authority.tick(1., both, weapons);
        assert_eq!(receive(&authority), [right_shot, left_shot]);
    }
    authority.tick(1., reload, weapons);
    assert_eq!(receive(&authority), ["fly_gear_reload_plr"; 2]);
    authority.tick(10., default(), weapons);
    authority.set_ammo(gun, 1, Some(0), 0).unwrap();
    authority.tick(0., both, weapons);
    assert_eq!(
        receive(&authority),
        [right_shot, "weapon.fivesevenlh_zm.dry_fire"]
    );

    authority.restore_offhand(0.1);
    assert_eq!(receive(&authority), ["weapon.fivesevendw_zm.equip"]);
    assert!(receive(&authority).is_empty());
}
