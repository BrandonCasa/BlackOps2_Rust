use super::*;
use crate::{
    audio::{self, SoundSource},
    presentation::PresentationAnimation,
    weapons::{WeaponAction, WeaponInventory, WeaponSignal},
};

pub(super) fn install(app: &mut App) {
    audio::install_survival(app);
    app.add_systems(Update, play.after(PresentationAnimation));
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
        local: bool,
        mut play: impl FnMut(&str),
    ) {
        let Some(gun) = inventory.active() else {
            return;
        };
        let mut emit = |id: &str, signal, left| {
            let event = match signal {
                WeaponSignal::Fire => {
                    if local
                        && inventory.shots_in_run == 1
                        && game.content.weapon_named(id).is_some_and(|gun| {
                            matches!(
                                gun.mechanics.fire,
                                crate::origins::content::FirePattern::Burst { .. }
                            )
                        })
                    {
                        play(&format!("{id}.start_fire"));
                    }
                    if inventory.hand_last_shot(left) {
                        "last_shot"
                    } else {
                        "shot"
                    }
                }
                WeaponSignal::DryFire => "dry_fire",
                // Play the start binding, if authored. The local animation
                // timeline owns the subsequent magazine and bolt sounds.
                WeaponSignal::Reload | WeaponSignal::ReloadStart if local => "reload",
                WeaponSignal::ReloadEmpty if local => "reload_empty",
                // The local rigs and equip clock already handle melee and
                // weapon switches. Their first-person cues stay local.
                _ => return,
            };
            if local {
                play(&format!("{id}.{event}"));
            } else {
                play(&format!("{id}.{event}_world"));
            }
        };
        if self.right != previous.right {
            emit(&gun.definition.0, self.right.1, false);
        }
        if self.left != previous.left
            && let Some((_, signal)) = self.left
            && let Some(partner) = game
                .content
                .weapon(&gun.definition)
                .and_then(|w| w.dual_weapon.as_ref())
        {
            emit(&partner.0, signal, true);
        }
    }
}

#[derive(Component)]
struct LastAttack(f32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RoundCue {
    Start(u32),
    End(u32),
    GameOver,
}

impl RoundCue {
    fn current(state: &Survival) -> Option<Self> {
        match (state.round, state.over, state.intermission > 0.) {
            (_, true, _) => Some(Self::GameOver),
            (0, _, _) => None,
            (n, _, true) => Some(Self::End(n)),
            (n, _, false) => Some(Self::Start(n)),
        }
    }

    fn alias(self) -> &'static str {
        match self {
            Self::Start(_) => "mus_zombie_round_start",
            Self::End(_) => "mus_zombie_round_over",
            Self::GameOver => "mus_zombie_game_over",
        }
    }
}

#[derive(Default)]
struct SceneAudio {
    performance: Option<(Entity, crate::maps::dead_air::voice::Performance)>,
    round: Option<RoundCue>,
    music: Vec<Entity>,
    emitters: Vec<Entity>,
}

impl SceneAudio {
    fn update(
        &mut self,
        commands: &mut Commands,
        game: &GameDefinition,
        round: Option<RoundCue>,
        exists: &Query<()>,
    ) {
        if self.round != round {
            self.round = round;
            // The mixer retires the old cue only once it admits the new
            // one. Never restart a song on a repeated network snapshot.
            if let Some(cue) = round {
                self.music.retain(|&e| exists.contains(e));
                self.music.push(audio::emit(
                    commands,
                    cue.alias(),
                    SoundSource::World(Vec3::ZERO),
                ));
            } else {
                // A rejected replacement can leave the previous cue alive.
                for music in self.music.drain(..) {
                    commands.entity(music).try_despawn();
                }
            }
        }
        if matches!(round, None | Some(RoundCue::GameOver)) {
            for emitter in self.emitters.drain(..) {
                commands.entity(emitter).try_despawn();
            }
            return;
        }
        for (i, emitter) in game.audio.emitters.iter().enumerate() {
            if self.emitters.get(i).is_some_and(|&e| exists.contains(e)) {
                continue;
            }
            let sound = audio::emit_loop(
                commands,
                emitter.alias.clone(),
                SoundSource::World(Vec3::from_array(emitter.position)),
            );
            if let Some(entry) = self.emitters.get_mut(i) {
                *entry = sound;
            } else {
                self.emitters.push(sound);
            }
        }
    }
}

fn play(
    mut commands: Commands,
    time: Res<Time>,
    game: Res<GameDefinition>,
    survival: Res<Survival>,
    client: Option<Res<Client>>,
    mut players: Query<(Entity, &Survivor, &Vitality, Option<&mut LastCue>)>,
    mut walkers: Query<(Entity, &Walker, Option<&mut LastAttack>)>,
    mut scene: Local<SceneAudio>,
    exists: Query<()>,
) {
    let local = local_slot(client.as_deref());
    let listening = players.iter().any(|(_, s, ..)| Some(s.id) == local);
    let round = RoundCue::current(&survival).filter(|_| listening);
    scene.update(&mut commands, &game, round, &exists);
    if round.is_none() || survival.over {
        scene.performance = None;
        return;
    }
    for (entity, s, life, previous) in &mut players {
        let cue = LastCue {
            weapon: WeaponCues::capture(&s.inventory),
            points: s.points,
            health: life.current().unwrap_or_default(),
        };
        let Some(mut previous) = previous else {
            commands.entity(entity).insert(cue);
            continue;
        };
        let is_local = Some(s.id) == local;
        if is_local && game.map == crate::maps::MapId::DeadAir && s.downed == 0. {
            let (owner, track) = scene.performance.get_or_insert_with(|| (entity, default()));
            if *owner != entity {
                *owner = entity;
                *track = default();
            }
            track.combat(
                &mut commands,
                &game,
                entity,
                s.id,
                &s.inventory,
                s.kills,
                time.delta_secs(),
            );
        }
        let source = SoundSource::attached(entity);
        if is_local && cue.health < previous.health {
            audio::emit(&mut commands, "evt_player_swiped", source);
        }
        if cue.points < previous.points {
            audio::emit(&mut commands, "zmb_cha_ching", source);
        }
        let muzzle = SoundSource::Entity {
            entity,
            offset: Vec3::Y * (s.player.eye_height - s.player.height * 0.5),
        };
        cue.weapon
            .play_changes(previous.weapon, &s.inventory, &game, is_local, |key| {
                if let Some(alias) = game.audio.bindings.get(key) {
                    audio::emit(&mut commands, alias.clone(), muzzle);
                } else if key.ends_with(".dry_fire_world") {
                    audio::emit(&mut commands, "wpn_generic_dryfire_npc", muzzle);
                }
            });
        *previous = cue;
    }
    for (entity, walker, previous) in &mut walkers {
        if let Some(mut previous) = previous {
            if walker.attack > previous.0 {
                audio::emit(
                    &mut commands,
                    "zmb_vocals_zombie_attack",
                    SoundSource::attached(entity),
                );
            }
            previous.0 = walker.attack;
        } else {
            commands.entity(entity).insert(LastAttack(walker.attack));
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
        cues.play_changes(previous, &replica, &game, true, |key| {
            keys.push(key.to_owned())
        });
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
    assert_eq!(receive(&authority), ["weapon.fivesevendw_zm.reload"]);
    authority.tick(gun.fire_interval, default(), weapons);
    assert_eq!(receive(&authority), ["weapon.fivesevenlh_zm.reload"]);
    authority.tick(10., default(), weapons);
    assert!(receive(&authority).is_empty());

    // Snapshots can skip the idle frame between consecutive volleys.
    for _ in 0..2 {
        authority.tick(1., both, weapons);
        assert_eq!(receive(&authority), [right_shot, left_shot]);
    }
    authority.tick(1., reload, weapons);
    assert_eq!(
        receive(&authority),
        [
            "weapon.fivesevendw_zm.reload",
            "weapon.fivesevenlh_zm.reload"
        ]
    );
    authority.tick(10., default(), weapons);
    authority.set_ammo(gun, 1, Some(0), 0).unwrap();
    authority.tick(0., both, weapons);
    assert_eq!(
        receive(&authority),
        [
            "weapon.fivesevendw_zm.last_shot",
            "weapon.fivesevenlh_zm.dry_fire"
        ]
    );

    authority.restore_offhand(0.1);
    // A shared equip is played only by the local rig clock.
    assert!(receive(&authority).is_empty());
}

#[test]
fn remote_triggers_never_emit_first_person_or_duplicate_reload_notes() {
    use crate::weapons::WeaponIntent;
    let game = crate::test_support::armed_game();
    let gun = game.content.weapon_named("weapon.fivesevendw_zm").unwrap();
    let mut authority = WeaponInventory::temporary(gun, 2);
    authority.set_ammo(gun, 1, Some(0), 0).unwrap();
    let mut replica = authority.clone();
    let mut previous = WeaponCues::capture(&replica);
    let mut receive = |authority: &WeaponInventory| {
        replica.apply_playback(authority.playback());
        let next = WeaponCues::capture(&replica);
        let mut keys = Vec::new();
        next.play_changes(previous, &replica, &game, false, |key| {
            keys.push(key.to_owned())
        });
        previous = next;
        keys
    };
    authority.tick(
        0.,
        WeaponIntent {
            pressed: true,
            secondary_pressed: true,
            ..default()
        },
        &game.content.weapons,
    );
    assert_eq!(
        receive(&authority),
        [
            "weapon.fivesevendw_zm.last_shot_world",
            "weapon.fivesevenlh_zm.dry_fire_world",
        ]
    );
    assert!(receive(&authority).is_empty());
    authority.set_ammo(gun, 0, Some(0), 12).unwrap();
    authority.tick(
        1.,
        WeaponIntent {
            reload: true,
            ..default()
        },
        &game.content.weapons,
    );
    assert_eq!(authority.hand_signal(false), WeaponSignal::ReloadEmpty);
    assert!(receive(&authority).is_empty());
}

#[test]
fn survival_installs_the_mixer_without_solo_gameplay_resources() {
    let mut app = crate::test_support::physics_app();
    app.insert_resource(State::new(crate::GameState::Playing))
        .insert_resource(crate::test_support::GAME.clone())
        .init_resource::<Survival>();
    install(&mut app);
    app.finish();
    let world = app.world_mut();
    let request = audio::emit(
        &mut world.commands(),
        "missing_survival_test_alias",
        SoundSource::World(Vec3::ZERO),
    );
    world.flush();
    // Exercise registration, request resolution and maintenance. Device
    // submission lives in Last and does not run in this test.
    world.run_schedule(Update);
    world.run_schedule(PostUpdate);
    assert!(world.get_entity(request).is_err());
}

#[test]
fn replicated_rounds_replace_music_once_and_release_map_emitters_on_reset() {
    use crate::audio::{Channel, SoundRequest};
    let mut game = crate::test_support::GAME.clone();
    game.audio.emitters = crate::test_support::AUDIO.audio.emitters.clone();
    let loops = game.audio.emitters.len();
    assert!(loops > 0);
    let mut app = App::new();
    let world = app.world_mut();
    world.spawn(Survivor::spawn(0, "Local".into(), &game));
    let actor = world.spawn(Walker::new(1)).id();
    app.insert_resource(game)
        .init_resource::<Time>()
        .init_resource::<Survival>()
        .add_systems(Update, play);
    let world = app.world_mut();
    let mut count = world.query_filtered::<Entity, With<SoundRequest>>();
    let mut step = |round, intermission, over, attack| {
        world.insert_resource(Survival {
            round,
            intermission,
            over,
            ..default()
        });
        world.get_mut::<Walker>(actor).unwrap().attack = attack;
        world.run_schedule(Update);
        count.iter(world).count()
    };
    assert_eq!(step(0, 0., false, 0.), 0);
    assert_eq!(step(1, 0., false, 0.), loops + 1);
    assert_eq!(step(1, 0., false, 0.), loops + 1);
    assert_eq!(step(1, 0., false, 0.75), loops + 2);
    assert_eq!(step(1, 0., false, 0.5), loops + 2);
    assert_eq!(step(1, 3., false, 0.), loops + 3);
    assert_eq!(step(1, 1., false, 0.), loops + 3);
    assert_eq!(step(2, 0., false, 0.), loops + 4);
    // Pending cue requests stay queued until mixer admission, but ambient
    // loops are released on the transition to game over.
    assert_eq!(step(2, 10., true, 0.), 5);
    assert_eq!(step(2, 9., true, 0.), 5);
    // Reset clears all pending music and leaves the one attack vocal alone.
    assert_eq!(step(0, 0., false, 0.), 1);
    let aliases = &crate::test_support::AUDIO.audio.aliases;
    for cue in [RoundCue::Start(1), RoundCue::End(1), RoundCue::GameOver] {
        assert!(
            aliases[cue.alias()]
                .native
                .iter()
                .any(|n| n.channel == Channel::Music && n.sound_index.is_some())
        );
    }
    assert!(
        aliases["zmb_vocals_zombie_attack"]
            .native
            .iter()
            .any(|n| n.channel == Channel::Dialogue && n.spatial && n.sound_index.is_some())
    );
}
