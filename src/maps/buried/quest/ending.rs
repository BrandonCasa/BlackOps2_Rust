//! The final machine reads the same three persisted towers and Navcard
//! readers as the other Victis maps. A button press consumes that progress.
use super::*;
use crate::{actions::Rumble, enemies::ActorRig, powerups::PowerupEffects};
const BLUE_LAMP: &str = "maps/zombie_buried/fx_buried_eg_blu";
const ORANGE_LAMP: &str = "maps/zombie_buried/fx_buried_eg_orng";
const NAVCARD: &str = "maps/zombie_buried/fx_buried_sq_bulb_yellow";
const STATS: [MapId; 3] = [MapId::TranZit, MapId::DieRise, MapId::Buried];
const SOCKETS: [&str; 6] = [
    "tag_light_1",
    "tag_light_2",
    "tag_light_3",
    "tag_bulb_1",
    "tag_bulb_2",
    "tag_bulb_3",
];

#[derive(Component)]
pub(super) struct Machine;
#[derive(Component)]
pub(super) struct Possessed {
    check: f32,
    spoken: bool,
}
#[derive(Component)]
pub(super) struct Eyes([Entity; 2]);

#[derive(Default, Resource)]
pub(super) struct Ending {
    lights: [Option<Entity>; 6],
    bulbs: [Option<Entity>; 6],
    synced: bool,
    armed: Option<Side>,
    pressed: Option<Side>,
    open: bool,
    elapsed: f32,
    quake: f32,
    reward: bool,
    grant: f32,
    last_vo: u32,
    possession: f32,
    possessed: Option<Entity>,
    cooldown: f32,
    dead: u32,
    drops: u32,
}

pub(super) fn setup(
    mut commands: Commands,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    mut state: ResMut<Ending>,
) {
    *state = default();
    let e = game
        .site("sq_endgame_machine")
        .spawn(&mut commands, &game, &server);
    let mut prompt = UseSite::new("press the red button").disabled();
    prompt.reach = 56. * INCH;
    commands
        .entity(e)
        .insert((Machine, prompt, ScriptAnimation::default()));
    for (i, &tag) in SOCKETS.iter().enumerate() {
        let socket = commands.spawn((SessionEntity, Transform::IDENTITY)).id();
        anchor(&mut commands, e, tag, socket);
        state.lights[i] = Some(socket);
    }
}

impl Ending {
    fn lights(&mut self, commands: &mut Commands, profile: &Profile) {
        self.synced = true;
        for i in 0..6 {
            if let Some(fx) = self.bulbs[i].take() {
                native_fx::stop(commands, fx);
            }
            let effect = if i < 3 {
                profile.tower(STATS[i]).map(|side| {
                    if side == Side::Maxis {
                        ORANGE_LAMP
                    } else {
                        BLUE_LAMP
                    }
                })
            } else {
                profile.applied(STATS[i - 3]).then_some(NAVCARD)
            };
            if let (Some(effect), Some(socket)) = (effect, self.lights[i]) {
                self.bulbs[i] = Some(native_fx::attach(
                    commands,
                    effect,
                    socket,
                    Transform::IDENTITY,
                ));
            }
        }
        self.armed = [Side::Maxis, Side::Richtofen]
            .into_iter()
            .find(|&side| profile.linked(side));
    }
}

pub(super) fn machine(
    mut commands: Commands,
    mut profile: ResMut<Profile>,
    mut state: ResMut<Ending>,
    mut voices: ResMut<Dialogue>,
    mut vision: ResMut<BuriedVision>,
    quest: Res<Quest>,
    mut assembly: ResMut<Assembly>,
    mut exploders: ResMut<Exploders>,
    mut uses: MessageReader<Activated>,
    mut machines: Query<(Entity, &Transform, &mut UseSite, &mut ScriptAnimation), With<Machine>>,
    players: Query<&Transform, With<Player>>,
    pieces: Query<(Entity, &Part)>,
) {
    if state.pressed.is_some() {
        return;
    }
    let Ok((machine, pose, mut prompt, mut animation)) = machines.single_mut() else {
        return;
    };
    if profile.is_changed() || !state.synced {
        state.lights(&mut commands, &profile);
    }
    let enabled = state.armed.is_some()
        && (quest.stage == Stage::Complete || quest.stage == Stage::Tower && quest.side.is_none());
    if !enabled && state.open {
        animation.play("o_zombie_end_game_close", false);
        sound(&mut commands, "zmb_endgame_mach_open", pose.translation);
        state.open = false;
        prompt.enabled = false;
    } else if enabled
        && !state.open
        && players
            .single()
            .is_ok_and(|p| p.translation.distance_squared(pose.translation) < (128. * INCH).powi(2))
    {
        animation.play("o_zombie_end_game_open", false);
        sound(&mut commands, "zmb_endgame_mach_open", pose.translation);
        state.open = true;
        prompt.enabled = true;
    }
    if !enabled || !state.open || !uses.read().any(|a| a.0 == machine) {
        return;
    }
    prompt.enabled = false;
    let side = state.armed.unwrap();
    state.pressed = Some(side);
    profile.reset_towers();
    state.lights(&mut commands, &profile);
    let tower = |part: &Part| matches!(part.recipe, Recipe::Maxis | Recipe::Richtofen);
    for (e, piece) in &pieces {
        if tower(piece) {
            commands.entity(e).despawn();
        }
    }
    if assembly.held[2].as_ref().is_some_and(tower) {
        assembly.held[2] = None;
    }
    sound(&mut commands, "zmb_endgame_mach_button", pose.translation);
    voices.queue.clear();
    if let Some(e) = voices.current.take() {
        audio::fade_out(&mut commands, e, 0.2);
    }
    let (ending, sequence) = if side == Side::Maxis {
        vision.maxis = true;
        voices.delay = 2.;
        ("maxis", "mrmrmrm")
    } else {
        exploders.set(666, false);
        voices.delay = 14.;
        ("richtofen", "rmrmrrmr")
    };
    for (number, speaker) in sequence.chars().enumerate() {
        let actor = if speaker == 'm' { "maxi" } else { "zmba" };
        voices
            .queue
            .push_back(format!("vox_{actor}_end_game_{ending}_wins_{number}"));
    }
}

pub(super) fn rewards(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    mut state: ResMut<Ending>,
    quest: Res<Quest>,
    mut session: ResMut<Session>,
    mut voices: ResMut<Dialogue>,
    mut effects: ResMut<PowerupEffects>,
    live: Query<(), With<SessionEntity>>,
    mut players: Query<
        (
            Entity,
            &Transform,
            &Vitality,
            &mut PerkInventory,
            &mut WeaponInventory,
        ),
        With<Player>,
    >,
) {
    let Ok((owner, t, life, mut perks, mut inventory)) = players.single_mut() else {
        return;
    };
    let dt = time.delta_secs();
    let standing = life.state() == LifeState::Standing;
    if quest.stage == Stage::Complete && standing {
        state.grant = (state.grant - dt).max(0.);
        if state.grant == 0.
            && let Some(perk) = game
                .content
                .perks
                .iter()
                .find(|p| !perks.owned.contains(&p.id))
        {
            perks.owned.insert(perk.id.clone());
            state.grant = 0.25;
        }
    }
    let Some(side) = state.pressed else { return };
    state.elapsed += dt;
    state.quake -= dt;
    let mut random = || session.random() as f32 / u32::MAX as f32;
    if side == Side::Richtofen && state.quake <= 0. && state.elapsed < 9. {
        if state.quake.abs() <= dt + 0.00001 && state.elapsed <= dt + 0.00001 {
            audio::emit(
                &mut commands,
                "zmb_sq_endgame_earthquake_rich",
                SoundSource::attached(owner),
            );
            commands.write_message(Rumble {
                origin: t.translation,
                radius: 99999. * INCH,
                seconds: 12.,
                strength: 0.5,
            });
        }
        state.quake = 0.25;
        commands.write_message(Rumble::player(t.translation, 1));
    }
    if side == Side::Maxis && state.quake <= 0. {
        if state.elapsed > dt {
            audio::emit(
                &mut commands,
                "zmb_sq_endgame_earthquake_max",
                SoundSource::attached(owner),
            );
            commands.write_message(Rumble {
                origin: t.translation,
                radius: 99999. * INCH,
                seconds: 1.5 + random() * 1.5,
                strength: 0.2 + random() * 0.2,
            });
            state.quake = 10. + 10. * random();
        }
        state.quake += 3. + 4. * random();
    }
    if !state.reward
        && voices.delay <= 0.
        && voices.queue.is_empty()
        && !voices.current.is_some_and(|e| live.contains(e))
    {
        state.reward = true;
        if side == Side::Richtofen {
            for i in 1..=4 {
                voices
                    .queue
                    .push_back(format!("vox_zmba_stuhlinger_1st_possession_{i}_0"));
            }
            voices
                .queue
                .push_back("vox_plr_1_stuhlinger_2nd_possession_1_0".into());
            for i in [2, 3, 5] {
                voices
                    .queue
                    .push_back(format!("vox_zmba_stuhlinger_2nd_possession_{i}_0"));
            }
            state.possession = 120. + 360. * random();
        }
    }
    if state.reward && side == Side::Richtofen {
        effects.fire_sale = effects.fire_sale.max(1.);
        if standing {
            if let Some(perk) = game.content.perks.iter().find(|p| p.third_weapon)
                && !perks.owned.contains(&perk.id)
            {
                perks.owned.insert(perk.id.clone());
            }
            if inventory.capacity() != 4 {
                inventory.grant_fourth_weapon();
            }
        }
        state.possession -= dt;
        if state.possession <= 0. {
            let mut next = session.random() % 7 + 1;
            while next == state.last_vo {
                next = session.random() % 7 + 1;
            }
            state.last_vo = next;
            voices
                .queue
                .push_back(format!("vox_zmba_stuhlinger_3rd_possession_{next}_0"));
            state.possession = 120. + (session.random() % 360) as f32;
        }
    }
}

pub(super) fn possession(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    mut session: ResMut<Session>,
    mut state: ResMut<Ending>,
    mut deaths: MessageReader<EnemyDeath>,
    spatial: SpatialQuery,
    sensors: crate::environment::SceneSensors,
    mut special: Query<(&mut Possessed, &Zombie, &Transform)>,
    spawned: Query<Entity, (Added<Zombie>, Without<ghosts::Ghost>)>,
    players: Query<(Entity, &Player, &Transform)>,
) {
    if !state.reward || state.pressed != Some(Side::Maxis) {
        return;
    }
    let dt = time.delta_secs();
    state.cooldown -= dt;
    let Some(e) = state.possessed else {
        if state.cooldown <= 0.
            && let Some(e) = spawned.iter().next()
        {
            state.possessed = Some(e);
            commands.entity(e).insert(Possessed {
                check: 2.,
                spoken: false,
            });
        }
        return;
    };
    let Ok((mut actor, zombie, pose)) = special.get_mut(e) else {
        state.possessed = None;
        state.cooldown = 30.;
        return;
    };
    if let Some(death) = deaths.read().find(|d| d.0.impact.target == e) {
        if death.0.impact.source.player_attributed() {
            session.award(500);
        }
        let pool = [
            "nuke",
            "full_ammo",
            "insta_kill",
            "double_points",
            "carpenter",
        ];
        let drop = pool[session.random() as usize % pool.len()];
        if crate::powerups::spawn_named(&mut commands, &game, &server, drop, pose.translation)
            .is_some()
        {
            state.drops += 1;
        }
        state.dead += 1;
        state.possessed = None;
        state.cooldown = 30.;
        return;
    }
    if actor.spoken || !zombie.completed_emerging() {
        return;
    }
    actor.check -= dt;
    if actor.check > 0. {
        return;
    }
    actor.check += 2.;
    let Ok((owner, player, body)) = players.single() else {
        return;
    };
    let eye = pose.translation + Vec3::Y * 24. * INCH;
    let delta = feet(player, body) - eye;
    if delta.xz().length_squared() >= (512. * INCH).powi(2) {
        return;
    }
    if let Ok(dir) = Dir3::new(delta)
        && spatial
            .cast_ray_predicate(
                eye,
                dir,
                delta.length(),
                false,
                &crate::environment::solids([owner, e]),
                &|hit| !sensors.contains(hit),
            )
            .is_some()
    {
        return;
    }
    let choice = [1, 3, 4, 6, 8, 9, 10, 11, 12, 13][session.random() as usize % 10];
    audio::emit(
        &mut commands,
        format!("vox_zmba_zombie_possession_{choice}_0"),
        SoundSource::attached(e),
    );
    actor.spoken = true;
}

pub(super) fn eyes(
    mut commands: Commands,
    state: Res<Ending>,
    rigs: Query<&ActorRig>,
    actors: Query<
        (Entity, &Vitality, Has<Possessed>, Option<&Eyes>),
        (With<Zombie>, Without<ghosts::Ghost>),
    >,
) {
    if state.pressed != Some(Side::Maxis) {
        return;
    }
    for (e, h, possessed, eyes) in &actors {
        if let Some(eyes) = eyes {
            if h.state() != LifeState::ActorAlive {
                for fx in eyes.0 {
                    native_fx::stop(&mut commands, fx);
                }
                commands.entity(e).remove::<Eyes>();
            }
            continue;
        }
        if h.state() != LifeState::ActorAlive {
            continue;
        }
        let Some(joints) = rigs
            .iter()
            .find_map(|r| Some([r.joint(e, "j_eyeball_le")?, r.joint(e, "j_eyeball_ri")?]))
        else {
            continue;
        };
        let effect = if possessed {
            "maps/zombie/fx_zombie_eye_single_blue"
        } else {
            "misc/fx_zombie_eye_single"
        };
        let eyes = joints
            .map(|joint| native_fx::attach(&mut commands, effect, joint, Transform::IDENTITY));
        commands.entity(e).insert(Eyes(eyes));
    }
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &mut World, result: &mut serde_json::Value) {
    let slots = world
        .query_filtered::<&WeaponInventory, With<Player>>()
        .single(world)
        .ok()
        .map(WeaponInventory::capacity);
    let effects = world.resource::<PowerupEffects>();
    let state = world.resource::<Ending>();
    result["ending"] = serde_json::json!({"available":state.armed,"open":state.open,"activated":state.pressed,
        "rewarded":state.reward,"elapsed":state.elapsed,"lights":state.bulbs.map(|e|e.is_some()),
        "weapon_slots":slots,"fire_sale":effects.fire_sale,"maxis_vision":world.resource::<BuriedVision>().maxis,
        "possessed":state.possessed.map(|e|e.to_bits()),"kills":state.dead,"drops":state.drops});
}
