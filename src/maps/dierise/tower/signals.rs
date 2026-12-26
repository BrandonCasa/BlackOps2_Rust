use super::*;
use std::collections::VecDeque;

const CENTER: Vec3 = Vec3::new(2207. * INCH, 3239. * INCH, -682. * INCH);
const BOLTS: &str = "maps/zombie_highrise/fx_highrise_sidequest_tower_bolts";
const MAX: &str = "maps/zombie_highrise/fx_highrise_dragon_fireball_max";
const RIC: &str = "maps/zombie_highrise/fx_highrise_dragon_fireball_ric";

#[derive(Component)]
pub(super) struct Dragon(Side);
#[derive(Component)]
pub(super) struct Leg(String);

#[derive(Resource, Default)]
pub(super) struct Sequence {
    lines: VecDeque<String>,
    silence: f32,
    tails: [Option<f32>; 2],
    current: [u8; 2],
    pending: [u8; 2],
    wait: [f32; 2],
    pub(super) delay_pads: f32,
    elapsed: f32,
    fired: bool,
    loop_sound: Option<Entity>,
    mouth: Option<Entity>,
    fire: Option<Entity>,
    hit: bool,
    next_perk: usize,
    clock: f32,
}

impl Sequence {
    pub(super) fn say(&mut self, line: impl Into<String>) {
        let line = line.into();
        if !self.lines.contains(&line) {
            self.lines.push_back(line);
        }
    }
    pub(super) fn tail(&mut self, index: usize) {
        self.tails[index] = Some(0.5);
        self.say(if index == 0 {
            "vox_maxi_sidequest_lion_balls_1"
        } else {
            "vox_maxi_sidequest_lion_balls_2"
        });
    }
    pub(super) fn fireworks(&mut self, side: Side, n: u8) {
        let i = usize::from(side == Side::Maxis);
        if self.pending[i] == 0 {
            self.wait[i] = 1.;
        }
        self.pending[i] += n;
    }
    pub(super) fn start_dragon(&mut self, tower: &mut Tower) {
        tower.stage = Stage::Fireball;
        self.elapsed = 0.;
        self.fired = false;
    }
}

fn lightning(commands: &mut Commands, game: &GameDefinition) {
    let mut pose = game.site("sq_zombie_launch_target").pose;
    pose.translation.y -= 88. * INCH;
    pose.rotation = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
    native_fx::emit(commands, BOLTS, pose);
}

pub(super) fn setup(
    mut commands: Commands,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    mut session: ResMut<Session>,
    mut tower: ResMut<Tower>,
    profile: Res<Profile>,
    mut fx: ResMut<Exploders>,
) {
    for source in named(&game, "fxanim").filter(|s| s.model() == "fxanim_zom_highrise_dragon_mod") {
        let mut animation = ScriptAnimation::default();
        animation.play("fxanim_zom_highrise_dragon_idle_anim", true);
        let side = if source.get("fxanim_scene_1") == "dragon_a" {
            Side::Maxis
        } else {
            Side::Richtofen
        };
        let id = source.spawn(&mut commands, &game, &server);
        commands.entity(id).insert((Dragon(side), animation));
    }
    if !session.difficulty.quests_enabled() {
        return;
    }
    tower.prior = profile.tower(MapId::DieRise);
    if let Some(side) = tower.prior {
        fx.set(if side == Side::Maxis { 903 } else { 1003 }, true);
        lightning(&mut commands, &game);
    }
    tower.winds = ["north", "south", "east", "west"];
    let mut colors = ["blk", "blu", "grn", "red"];
    let mut sites = named(&game, "sq_tile_loc_random").collect::<Vec<_>>();
    crate::economy::source_shuffle(&mut tower.winds, &mut session);
    crate::economy::source_shuffle(&mut colors, &mut session);
    crate::economy::source_shuffle(&mut sites, &mut session);
    for (i, color) in colors.into_iter().enumerate() {
        let wind = tower.winds[i];
        let a = if wind == "north" {
            game.site("sq_tile_loc_north")
        } else {
            sites[i]
        };
        let b = sites[i + 4];
        for (label, spot) in [
            (format!("tile_{wind}_{color}"), a),
            (format!("tile_{}_{color}", i + 1), b),
        ] {
            prop(
                &mut commands,
                &game,
                &server,
                game.site(&label).model(),
                spot.pose,
            );
        }
        tower
            .tiles
            .push((wind, color, i + 1, a.pose.translation, b.pose.translation));
    }
    for s in named(&game, "sq_tower_leg") {
        let leg = s
            .get("script_noteworthy")
            .strip_prefix("sq_tower_")
            .expect("tower wind");
        commands.spawn((
            SessionEntity,
            Leg(leg.to_string()),
            s.pose,
            target(s.collider.clone().expect("tower leg volume")),
        ));
    }
}

pub(super) fn legs(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut tower: ResMut<Tower>,
    mut seq: ResMut<Sequence>,
    mut hits: MessageReader<EnvironmentalHit>,
    legs: Query<(&Leg, &Transform)>,
    session: Res<Session>,
    mut fx: ResMut<Exploders>,
    players: Query<&crate::weapons::WeaponInventory, With<Player>>,
    game: Res<GameDefinition>,
) {
    if tower.stage != Stage::Tower {
        hits.clear();
        return;
    }
    let side = tower.side.unwrap();
    let id = if side == Side::Maxis { 902 } else { 1002 };
    if let Some(round) = tower.failed_round {
        if round >= session.round {
            hits.clear();
            return;
        }
        tower.failed_round = None;
        tower.attempts = 0;
        tower.strikes = 0;
        tower.leg_delay = 2.;
    }
    if tower.leg_delay > 0. {
        tower.leg_delay -= time.delta_secs();
        if tower.leg_delay <= 0. {
            fx.set(id, true);
        }
        hits.clear();
        return;
    }
    for h in hits.read() {
        let Ok((leg, pose)) = legs.get(h.target) else {
            continue;
        };
        let Ok(inventory) = players.get(h.attacker) else {
            continue;
        };
        let armed = inventory
            .melee_definition(&game.content.weapons)
            .is_some_and(|w| w.id.0.contains("tazer_knuckles"));
        if !armed || h.native_mod != Some(7) {
            continue;
        }
        tower.attempts += 1;
        if tower.winds[tower.strikes] == leg.0 {
            tower.strikes += 1;
            sound(
                &mut commands,
                &format!("zmb_sq_leg_powerup_{}", tower.strikes),
                pose.translation,
            );
            flash(&mut commands, *pose);
        } else {
            tower.strikes = 0;
            sound(&mut commands, "zmb_sq_leg_powerdown", pose.translation);
        }
        if tower.strikes == 4 {
            tower.stage = Stage::Reward;
            fx.set(id, false);
            fx.set(903, side == Side::Maxis);
            fx.set(1003, side == Side::Richtofen);
            seq.elapsed = 0.;
            if let Some(e) = seq.loop_sound.take() {
                audio::fade_out(&mut commands, e, 2.);
            }
            sound(&mut commands, "zmb_sq_tower_powerup_start_2", CENTER);
            break;
        }
        if tower.attempts == 4 {
            tower.failed_round = Some(session.round);
            fx.set(id, false);
            sound(&mut commands, "zmb_sq_leg_powerdown", pose.translation);
            break;
        }
    }
}

pub(super) fn advance(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut t: ResMut<Tower>,
    mut seq: ResMut<Sequence>,
    mut fx: ResMut<Exploders>,
    game: Res<GameDefinition>,
    mut dragons: Query<(Entity, &Dragon, &mut ScriptAnimation)>,
    names: Query<(Entity, &Name)>,
    parents: Query<&ChildOf>,
    mut players: Query<(&Transform, &mut PerkInventory), With<Player>>,
    mut fire: Query<&mut Transform, Without<Player>>,
    mut profile: ResMut<Profile>,
    mut achievements: ResMut<crate::achievements::Achievements>,
) {
    let dt = time.delta_secs();
    seq.delay_pads = (seq.delay_pads - dt).max(0.);
    let Some(side) = t.side else { return };
    let maxis = side == Side::Maxis;
    let family = if maxis { 900 } else { 1000 };
    let ball = if maxis { MAX } else { RIC };
    let last = seq.elapsed;
    seq.elapsed += dt;
    if t.stage == Stage::Launchers
        && !maxis
        && t.launched >= 16
        && t.positioned == 4
        && seq.delay_pads == 0.
    {
        seq.fireworks(side, 2);
        seq.start_dragon(&mut t);
    }
    if t.stage == Stage::Fireball {
        if seq.pending[usize::from(maxis)] > 0 {
            seq.elapsed = 0.;
            return;
        }
        if !seq.fired {
            seq.fired = true;
            fx.trigger(family + 1);
            if let Some((dragon, _, _)) = dragons.iter().find(|(_, d, _)| d.0 == side) {
                let mouth = names
                    .iter()
                    .find(|(e, n)| {
                        n.as_str() == "tag_mouth_fx"
                            && parents.iter_ancestors(*e).any(|a| a == dragon)
                    })
                    .map_or(dragon, |(e, _)| e);
                seq.mouth = Some(native_fx::attach(
                    &mut commands,
                    ball,
                    mouth,
                    Transform::IDENTITY,
                ));
                audio::emit(
                    &mut commands,
                    "zmb_sq_fireball_start",
                    SoundSource::attached(mouth),
                );
                seq.loop_sound = Some(audio::emit_loop(
                    &mut commands,
                    "zmb_sq_fireball_loop",
                    SoundSource::attached(mouth),
                ));
            }
        }
        if last < 0.1 && seq.elapsed >= 0.1 {
            for (_, d, mut animation) in &mut dragons {
                if d.0 == side {
                    animation.play(
                        if maxis {
                            "fxanim_zom_highrise_dragon_a_anim"
                        } else {
                            "fxanim_zom_highrise_dragon_b_anim"
                        },
                        false,
                    );
                }
            }
        }
        let duration = motion::wait(if maxis { 180. / 30. } else { 100. / 30. });
        if seq.elapsed < 0.1 + duration {
            return;
        }
        if let Some(e) = seq.mouth.take() {
            native_fx::stop(&mut commands, e);
        }
        if let Some(e) = seq.loop_sound.take() {
            audio::fade_out(&mut commands, e, 2.);
        }
        sound(&mut commands, "zmb_sq_fireball_end", CENTER);
        sound(&mut commands, "zmb_sq_tower_powerup_start_1", CENTER);
        seq.loop_sound = Some(audio::emit_loop(
            &mut commands,
            "zmb_sq_tower_powerup_loop_1",
            SoundSource::World(CENTER),
        ));
        fx.set(family + 2, true);
        seq.say(if maxis {
            "vox_maxi_sidequest_punch_tower_0"
        } else {
            "vox_zmba_sidequest_punch_tower_0"
        });
        t.stage = Stage::Tower;
        return;
    }
    if t.stage != Stage::Reward {
        return;
    }
    if last < 1. && seq.elapsed >= 1. {
        lightning(&mut commands, &game);
    }
    if seq.elapsed < 2. {
        return;
    }
    if last < 2. {
        fx.trigger(family + 1);
        audio::emit_loop(
            &mut commands,
            "zmb_sq_tower_powerup_loop_2",
            SoundSource::World(CENTER),
        );
        let origin = if maxis {
            Vec3::new(1068., 3340.5, 1362.)
        } else {
            Vec3::new(1946., 3338., -608.)
        };
        let e = commands
            .spawn((
                SessionEntity,
                Transform::from_translation(origin * INCH),
                Visibility::Inherited,
            ))
            .id();
        native_fx::attach(&mut commands, ball, e, Transform::IDENTITY);
        seq.fire = Some(e);
        return;
    }
    let Ok((p, mut inventory)) = players.single_mut() else {
        return;
    };
    if !seq.hit {
        let Some(e) = seq.fire else { return };
        let Ok(mut pose) = fire.get_mut(e) else {
            return;
        };
        let delta = p.translation - pose.translation;
        if delta.length() > 48. * INCH {
            pose.translation += delta.normalize() * (dt * 20. * 48. * INCH).min(delta.length());
            return;
        }
        pose.translation = p.translation;
        seq.clock += dt;
        if seq.clock < 1.5 {
            return;
        }
        flash(&mut commands, *pose);
        commands.entity(e).despawn();
        seq.hit = true;
        seq.clock = 0.;
        profile.complete(MapId::DieRise, side);
        crate::achievements::earn(
            &mut achievements,
            "ZM_DLC1_HIGHRISE_SIDEQUEST",
            "High Maintenance",
        );
        seq.say(if maxis {
            "vox_maxi_sidequest_tower_complete_0"
        } else {
            "vox_zmba_sidequest_spire_complete_0"
        });
    }
    seq.clock -= dt;
    if seq.clock <= 0. {
        while let Some(perk) = game.content.perks.get(seq.next_perk) {
            seq.next_perk += 1;
            if inventory.owned.contains(&perk.id) {
                continue;
            }
            if perk.id == game.solo_revive.perk {
                inventory.solo_charges = inventory.solo_charges.max(1);
            }
            inventory.owned.insert(perk.id.clone());
            seq.clock = 1.;
            return;
        }
        t.stage = Stage::Complete;
    }
}

pub(super) fn play(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut seq: ResMut<Sequence>,
    game: Res<GameDefinition>,
    players: Query<&Transform, With<Player>>,
) {
    let dt = time.delta_secs();
    seq.silence -= dt;
    if seq.silence <= 0.
        && let Some(name) = seq.lines.pop_front()
        && let Some(alias) = game.audio.aliases.get(&name)
        && let Ok(p) = players.single()
    {
        seq.silence = alias.native.iter().find_map(|a| a.seconds).unwrap_or(1.) + 0.25;
        sound(&mut commands, &name, p.translation);
    }
    for i in 0..2 {
        let prefix = ["r", "m"][i];
        let key = if let Some(delay) = seq.tails[i].as_mut() {
            *delay -= dt;
            if *delay > 0. {
                continue;
            }
            seq.tails[i] = None;
            format!("{prefix}_drg_tail")
        } else if seq.pending[i] > 0 && seq.current[i] < 7 {
            seq.wait[i] -= dt;
            if seq.wait[i] > 0. {
                continue;
            }
            let n = seq.current[i];
            seq.current[i] += 1;
            seq.pending[i] -= 1;
            seq.wait[i] = 2.;
            format!("{prefix}_drg_firework_{n}")
        } else {
            continue;
        };
        let origin = game.site(&key).pose;
        let spark = if i == 0 {
            "maps/zombie_highrise/fx_highrise_dragon_spark_ric"
        } else {
            "maps/zombie_highrise/fx_highrise_dragon_spark_max"
        };
        native_fx::emit(&mut commands, spark, origin);
        sound(&mut commands, "zmb_sq_fireworks_start", origin.translation);
        audio::emit_loop(
            &mut commands,
            "zmb_sq_sparkler_loop",
            SoundSource::World(origin.translation),
        );
    }
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &mut World, data: &mut serde_json::Value) {
    data["legs"] = serde_json::json!(world.query::<(Entity,&Leg,&Transform)>().iter(world)
        .map(|(e,l,t)|serde_json::json!({"entity":e.to_bits(),"wind":l.0,"position":t.translation}))
        .collect::<Vec<_>>());
    if let Some(seq) = world.get_resource::<Sequence>() {
        data["fireworks"] = serde_json::json!(seq.current);
    }
}
