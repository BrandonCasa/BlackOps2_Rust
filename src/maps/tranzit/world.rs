use super::*;
use crate::{
    actions::Rumble,
    damage::EnemyDeath,
    life::{LifeState, Vitality},
    solo_revive::PerkInventory,
};

pub(super) fn install(app: &mut App) {
    app.add_systems(
        OnEnter(GameState::StartingSession),
        setup.in_set(SessionSetup::World),
    )
    .add_systems(
        FixedUpdate,
        (
            (lava, fall, reactor).chain().in_set(GameStep::Combat),
            glass.after(GameStep::Combat).before(GameStep::Damage),
            fire_death
                .after(GameStep::Rewards)
                .before(GameStep::Zombies),
            (interact, signals).chain().in_set(UseMap),
        )
            .run_if(in_state(GameState::Playing)),
    );
}

#[derive(Component)]
pub(super) struct WorldState {
    pits: Vec<Pit>,
    reactor: Volume,
    fall: Volume,
    restart: Transform,
    falling: f32,
    player_burn: f32,
    player_damage: f32,
    burning_audio: Option<Entity>,
    pub burns: u32,
    explosions: u32,
    release: f32,
    released: bool,
    rumble: f32,
    flush: f32,
    bears: u8,
    delay: Option<f32>,
    surprise: bool,
    wires: Vec<(Vec3, f32)>,
}

struct Pit {
    trigger: Volume,
    extra: Option<Volume>,
    scale: f32,
}
impl Pit {
    fn contains(&self, point: Vec3) -> bool {
        self.trigger.pose.translation.distance_squared(point) < (1500. * INCH).powi(2)
            && self.trigger.contains(point)
            && self.extra.as_ref().is_none_or(|e| e.contains(point))
    }
}

#[derive(Component)]
struct Bear {
    index: u8,
    idle: Entity,
}
#[derive(Component)]
struct Burning {
    left: f32,
    tick: f32,
    source: Entity,
    flames: Entity,
    extra: Option<Entity>,
}

#[derive(Component)]
struct Glass {
    broken: &'static str,
    delay: Option<f32>,
}

fn setup(mut commands: Commands, game: Res<GameDefinition>, server: Res<AssetServer>) {
    for pane in game.sites.iter().filter(|s| s.named("transit_glass")) {
        // Native model bounds. The larger pane's origin is five inches
        // below the geometric center. Use the authored orientation as-is.
        let (width, height, offset, broken) = match pane.model() {
            "p6_zm_window_dest_glass_small" => {
                (44., 78., 0., "p6_zm_window_dest_glass_small_broken")
            }
            "p6_zm_window_dest_glass_big" => (126., 178., 5., "p6_zm_window_dest_glass_big_broken"),
            _ => continue,
        };
        let collider = Collider::compound(vec![(
            Vec3::Y * (offset * INCH),
            Quat::IDENTITY,
            Collider::cuboid(0.5 * INCH, height * INCH, width * INCH),
        )]);
        let id = pane.spawn(&mut commands, &game, &server);
        commands.entity(id).insert((
            Glass {
                broken,
                delay: None,
            },
            shootable(collider, EnvironmentOwner::Ambience),
            blast_target(),
        ));
    }
    let pits = game
        .sites
        .iter()
        .filter(|s| s.named("lava_damage"))
        .filter_map(|site| {
            let scale = site.get("script_float").parse().unwrap_or(1.);
            if scale < 0.1 {
                return None;
            }
            let extra = (!site.get("target").is_empty())
                .then(|| Volume::new(game.site(site.get("target"))));
            Some(Pit {
                trigger: Volume::new(site),
                extra,
                scale,
            })
        })
        .collect();
    let wires = game
        .sites
        .iter()
        .filter(|s| s.get("targetname").starts_with("power_line_"))
        .map(|s| {
            let anchor = game
                .sites
                .iter()
                .find(|point| point.get("target") == s.get("targetname"))
                .unwrap_or(s);
            (anchor.pose.translation, 0.)
        })
        .collect();
    commands.spawn((
        SessionEntity,
        WorldState {
            pits,
            wires,
            reactor: Volume::new(game.site("zone_prr")),
            fall: Volume::new(game.site("transit_falling_death")),
            restart: game.site("control_room_respawn").pose,
            falling: 0.,
            player_burn: 0.,
            player_damage: 0.,
            burning_audio: None,
            burns: 0,
            explosions: 0,
            release: 0.,
            released: false,
            rumble: 0.,
            flush: 0.,
            bears: 0,
            delay: None,
            surprise: false,
        },
        Morse::new(),
    ));
    for (index, point) in [
        inches(-7562., 4570., -19.),
        inches(7914., -6557., 269.),
        inches(1864., -7., -19.),
    ]
    .into_iter()
    .enumerate()
    {
        let idle = audio::emit_loop(&mut commands, "zmb_meteor_loop", SoundSource::World(point));
        commands.spawn((
            SessionEntity,
            Transform::from_translation(point),
            UseSite::new("activate teddy bear"),
            Bear {
                index: index as u8,
                idle,
            },
        ));
    }
}

fn glass(
    mut commands: Commands,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    time: Res<Time<Fixed>>,
    mut panes: Query<(Entity, &mut Glass, &Transform)>,
    players: Query<(), With<Player>>,
    mut hits: MessageReader<EnvironmentalHit>,
) {
    for (entity, mut pane, pose) in &mut panes {
        if let Some(delay) = &mut pane.delay {
            *delay -= time.delta_secs();
            if *delay <= f32::EPSILON {
                prop(&mut commands, &game, &server, pane.broken, *pose);
                commands.entity(entity).despawn();
            }
        }
    }
    for hit in hits.read() {
        if !players.contains(hit.attacker) {
            continue;
        }
        let Ok((_, mut pane, pose)) = panes.get_mut(hit.target) else {
            continue;
        };
        if pane.delay.is_none() {
            pane.delay = Some(0.1);
            sound(&mut commands, "fly_glass_break", pose.translation);
            native_fx::emit(
                &mut commands,
                "maps/zombie/fx_zmb_tranzit_window_dest_lg",
                *pose,
            );
        }
    }
}

fn interact(
    mut commands: Commands,
    mut uses: MessageReader<Activated>,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    mut states: Query<&mut WorldState>,
    players: Query<(&Player, &Transform)>,
    bears: Query<(&Bear, &Transform)>,
) {
    let Ok(mut state) = states.single_mut() else {
        return;
    };
    let dt = time.delta_secs();
    for event in uses.read() {
        let Ok((bear, pose)) = bears.get(event.0) else {
            continue;
        };
        let bit = 1u8 << bear.index;
        if state.bears & bit != 0 {
            continue;
        }
        state.bears |= bit;
        audio::fade_out(&mut commands, bear.idle, 1.);
        sound(&mut commands, "zmb_meteor_activate", pose.translation);
        commands.entity(event.0).despawn();
        if state.bears == 7 {
            state.delay = Some(1.)
        }
    }
    if let Some(delay) = state.delay {
        if delay <= dt {
            state.delay = None;
            state.surprise = true;
            if game.audio.aliases.contains_key("mus_zmb_secret_song") {
                audio::emit(
                    &mut commands,
                    "mus_zmb_secret_song",
                    SoundSource::World(Vec3::ZERO),
                );
            }
        } else {
            state.delay = Some(delay - dt);
        }
    }
    state.flush = (state.flush - dt).max(0.);
    if state.flush <= 0.
        && let Ok((player, pose)) = players.single()
    {
        let point = inches(11182., 7584., -596.);
        let feet = pose.translation - Vec3::Y * player.height * 0.5;
        if (feet.y - point.y).abs() <= 5. * INCH
            && point.xz().distance_squared(feet.xz()) < (150. * INCH).powi(2)
        {
            sound(&mut commands, "zmb_toilet_flush", point);
            state.flush = 5.1;
        }
    }
}

fn lava(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut states: Query<&mut WorldState>,
    on_bus: Res<OnBus>,
    players: Query<(Entity, &Transform, &Player, &Vitality, &PerkInventory)>,
    mut zombies: Query<(Entity, &Transform, &Vitality, Option<&mut Burning>), With<Zombie>>,
    mut queue: ResMut<DamageQueue>,
) {
    let (Ok(mut state), Ok((owner, pose, player, life, perks))) =
        (states.single_mut(), players.single())
    else {
        return;
    };
    let dt = time.delta_secs();
    state.player_burn = (state.player_burn - dt).max(0.);
    state.player_damage = (state.player_damage - dt).max(0.);
    let feet = pose.translation - Vec3::Y * (player.height * 0.5 - INCH);
    if state.player_damage <= 0.
        && life.state() == LifeState::Standing
        && !on_bus.0
        && let Some(pit) = state.pits.iter().find(|p| p.contains(feet))
    {
        let scale = pit.scale;
        let jug = perks.owned.iter().any(|id| id.0 == "perk.juggernog")
            && life.current().is_some_and(|hp| hp > 100);
        let amount = if jug {
            15
        } else {
            (15. * scale).round().max(1.) as u32
        };
        impact(
            &mut queue,
            owner,
            owner,
            feet,
            ImpactSource::Environment("lava".into()),
            DamageCategory::Fire,
            amount,
        );
        state.player_damage = 0.5;
        state.player_burn = scale.min(1.5);
        state.burns += 1;
        if state.burning_audio.is_none() {
            state.burning_audio = Some(audio::emit_loop(
                &mut commands,
                "evt_plr_fire_loop",
                SoundSource::attached(owner),
            ));
            native_fx::emit(
                &mut commands,
                "env/fire/fx_fire_zombie_md",
                Transform::from_translation(feet),
            );
        }
    }
    if state.player_burn <= 0.
        && let Some(looping) = state.burning_audio.take()
    {
        audio::fade_out(&mut commands, looping, 0.25);
    }
    let mut burning = zombies
        .iter()
        .filter(|(_, _, _, fire)| fire.is_some())
        .count();
    let eye = player.eye(pose);
    for (enemy, enemy_pose, health, fire) in &mut zombies {
        if health.state() != LifeState::ActorAlive {
            continue;
        }
        let spot = enemy_pose.translation;
        if let Some(mut burning) = fire {
            burning.left -= dt;
            burning.tick -= dt;
            if burning.left <= 0. {
                burning.extinguish(&mut commands);
                commands.entity(enemy).remove::<Burning>();
            } else if burning.tick <= 0. {
                burning.tick += 1.;
                if burning.extra.is_none() {
                    burning.extra = Some(native_fx::attach(
                        &mut commands,
                        "env/fire/fx_fire_zombie_md",
                        enemy,
                        Transform::from_translation(inches(0., 12., 28.)),
                    ));
                }
                if eye.distance_squared(spot + Vec3::Y * 60. * INCH) < (25. * INCH).powi(2) {
                    impact(
                        &mut queue,
                        owner,
                        owner,
                        eye,
                        ImpactSource::Environment("lava.zombie".into()),
                        DamageCategory::Fire,
                        2,
                    );
                }
            }
        } else if burning < 6
            && state
                .pits
                .iter()
                .any(|pit| pit.contains(spot + Vec3::Y * INCH))
        {
            burning += 1;
            let flames = native_fx::attach(
                &mut commands,
                "env/fire/fx_fire_lava_player_torso",
                enemy,
                Transform::from_translation(inches(0., 0., 34.)),
            );
            let source =
                audio::emit_loop(&mut commands, "zmb_fire_loop", SoundSource::attached(enemy));
            commands.entity(enemy).insert(Burning {
                left: 12.,
                tick: 1.,
                source,
                flames,
                extra: None,
            });
            if health
                .current()
                .is_some_and(|hp| hp > health.maximum() / 2 && hp > 1)
            {
                impact(
                    &mut queue,
                    owner,
                    enemy,
                    spot,
                    ImpactSource::Environment("lava".into()),
                    DamageCategory::Fire,
                    1,
                );
            }
        }
    }
}
impl Burning {
    fn extinguish(&self, commands: &mut Commands) {
        audio::fade_out(commands, self.source, 0.25);
        native_fx::stop(commands, self.flames);
        if let Some(extra) = self.extra {
            native_fx::stop(commands, extra)
        }
    }
}

fn fire_death(
    mut commands: Commands,
    mut deaths: MessageReader<EnemyDeath>,
    burning: Query<(&Transform, &Burning)>,
    players: Query<Entity, With<Player>>,
    mut states: Query<&mut WorldState>,
    bodies: Query<(Entity, &Transform, &Vitality), Or<(With<Zombie>, With<Player>)>>,
    mut queue: ResMut<DamageQueue>,
) {
    let Ok(mut state) = states.single_mut() else {
        return;
    };
    let Ok(owner) = players.single() else { return };
    for death in deaths.read() {
        let event = &death.0.impact;
        let Ok((pose, flames)) = burning.get(event.target) else {
            continue;
        };
        flames.extinguish(&mut commands);
        commands.entity(event.target).try_remove::<Burning>();
        if matches!(
            event.source.id(),
            "weapon.tazer_knuckles_zm" | "weapon.jetgun_zm"
        ) {
            continue;
        }
        state.explosions += 1;
        native_fx::emit(
            &mut commands,
            "maps/zombie/fx_zmb_tranzit_lava_torso_explo",
            Transform::from_translation(pose.translation + Vec3::Y * 34. * INCH),
        );
        for (target, body, health) in &bodies {
            if !matches!(health.state(), LifeState::Standing | LifeState::ActorAlive) {
                continue;
            }
            let distance = body.translation.distance(pose.translation) / (128. * INCH);
            if distance < 1. {
                impact(
                    &mut queue,
                    owner,
                    target,
                    pose.translation,
                    ImpactSource::Environment("lava.explosion".into()),
                    DamageCategory::Explosive,
                    (30. - distance * 15.).round() as u32,
                );
            }
        }
    }
}

fn fall(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    mut states: Query<&mut WorldState>,
    mut players: Query<(Entity, &mut Transform, &mut Player, &PerkInventory)>,
    mut assembly: ResMut<Assembly>,
    mut queue: ResMut<DamageQueue>,
) {
    let (Ok(mut state), Ok((owner, mut pose, mut player, perks))) =
        (states.single_mut(), players.single_mut())
    else {
        return;
    };
    let dt = time.delta_secs();
    if state.falling > 0. {
        state.falling = (state.falling - dt).max(0.);
        if state.falling == 0. {
            player.velocity = Vec3::ZERO;
            pose.translation =
                state.restart.translation + Vec3::Y * (20. * INCH + player.height * 0.5);
        }
    } else if state.fall.contains(pose.translation) {
        for slot in &mut assembly.held {
            if let Some(item) = slot.take() {
                let original = game
                    .sites
                    .iter()
                    .find(|s| s.id == item.source)
                    .map_or(state.restart, |s| s.pose);
                assembly::spawn_part(&mut commands, &server, &game, item, original);
            }
        }
        impact(
            &mut queue,
            owner,
            owner,
            pose.translation,
            ImpactSource::OutOfBounds,
            DamageCategory::Environmental,
            100_000,
        );
        state.player_burn = 2.;
        if perks.solo_charges > 0 {
            state.falling = 0.75;
        }
    }
}

fn reactor(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut states: Query<&mut WorldState>,
    switches: Query<&UseSite, With<power::Switch>>,
    assembly: Res<Assembly>,
    power: Res<Power>,
    zombies: Query<(Entity, &Transform), With<Zombie>>,
    players: Query<(Entity, &Transform), With<Player>>,
    mut queue: ResMut<DamageQueue>,
    mut fx: ResMut<Exploders>,
    access: Res<ZoneAccess>,
) {
    let (Ok(mut state), Ok((owner, player))) = (states.single_mut(), players.single()) else {
        return;
    };
    if power.on {
        state.released = true;
    }
    let first = !state.released && !power.on;
    let in_progress = assembly.built(Recipe::Switch) && switches.single().is_ok_and(|s| !s.enabled);
    if !in_progress {
        if state.release > 0. {
            fx.set(500, false);
        }
        state.release = 0.;
        return;
    }
    let dt = time.delta_secs();
    state.release += dt;
    if state.release < 0.3 {
        return;
    }
    if first {
        fx.set(500, true);
    }
    state.rumble -= dt;
    if state.rumble <= 0. {
        state.rumble = 1.;
        if access
            .occupied
            .iter()
            .any(|z| matches!(z.0.as_str(), "zone.prr" | "zone.pcr"))
        {
            Rumble::explosion(&mut commands, player.translation, [0.25, 1., 400. * INCH]);
        }
        if first {
            let protected = inches(11344., 7590., -729.);
            for (target, pose) in &zombies {
                if state.reactor.contains(pose.translation)
                    && protected.distance_squared(pose.translation) > (350. * INCH).powi(2)
                {
                    impact(
                        &mut queue,
                        owner,
                        target,
                        pose.translation,
                        ImpactSource::Environment("reactor".into()),
                        DamageCategory::Lightning,
                        1_000_000,
                    );
                }
            }
        }
    }
}

#[derive(Component)]
struct Morse {
    intervals: Vec<(bool, f32)>,
    step: usize,
    next: f32,
    lights: Vec<Entity>,
    pulses: u32,
}
impl Morse {
    fn new() -> Self {
        let mut intervals = Vec::new();
        const DOT: f32 = 1.2 / 10.;
        const CODE: [&str; 26] = [
            ".-", "-...", "-.-.", "-..", ".", "..-.", "--.", "....", "..", ".---", "-.-", ".-..",
            "--", "-.", "---", ".--.", "--.-", ".-.", "...", "-", "..-", "...-", ".--", "-..-",
            "-.--", "--..",
        ];
        for message in [
            "we shall prevail",
            "help me so i can help you",
            "the future is ours to destroy",
            "power is knowledge",
            "go to the light",
            "stay close to me",
            "energy can only be transformed",
        ] {
            for word in message.split_whitespace() {
                for letter in word.bytes() {
                    for pulse in CODE[(letter - b'a') as usize].bytes() {
                        intervals.push((true, if pulse == b'.' { DOT } else { DOT * 3. }));
                        intervals.push((false, DOT));
                    }
                    intervals.push((false, DOT * 3.));
                }
                intervals.push((false, DOT * 7.));
            }
            intervals.push((false, 15.));
        }
        Self {
            intervals,
            step: 0,
            next: 0.,
            lights: Vec::with_capacity(4),
            pulses: 0,
        }
    }
    fn clear(&mut self, commands: &mut Commands) {
        for light in self.lights.drain(..) {
            native_fx::stop(commands, light)
        }
    }
}

fn signals(
    mut commands: Commands,
    power: Res<Power>,
    mut fx: ResMut<Exploders>,
    time: Res<Time<Fixed>>,
    mut query: Query<(&mut WorldState, &mut Morse)>,
    mut session: ResMut<Session>,
) {
    let Ok((mut state, mut morse)) = query.single_mut() else {
        return;
    };
    if power.is_changed() {
        fx.set(490, power.on);
    }
    if !power.on {
        morse.step = 0;
        morse.next = 0.;
        morse.clear(&mut commands);
        return;
    }
    let dt = time.delta_secs();
    for (point, until) in &mut state.wires {
        *until -= dt;
        if *until <= 0. {
            *until = 3. + 7. * (session.random() as f32 / u32::MAX as f32);
            native_fx::emit(
                &mut commands,
                "maps/zombie/fx_zmb_tranzit_spark_blue_lg_os",
                Transform::from_translation(*point),
            );
        }
    }
    morse.next -= dt;
    if morse.next > 0. {
        return;
    }
    morse.clear(&mut commands);
    let (active, period) = morse.intervals[morse.step];
    morse.next += period;
    morse.step = (morse.step + 1) % morse.intervals.len();
    if active {
        morse.pulses += 1;
        for (index, point) in [
            inches(1448., -766., 133.5),
            inches(1144., -435., 121.),
            inches(7965., -460., 814.),
            inches(7328., -462., 1582.),
        ]
        .into_iter()
        .enumerate()
        {
            let mut pose = Transform::from_translation(point);
            if index == 0 {
                pose.rotate_y(std::f32::consts::FRAC_PI_2);
            }
            let name = if index < 2 {
                "maps/zombie/fx_zmb_morsecode_traffic_loop"
            } else {
                "maps/zombie/fx_zmb_morsecode_loop"
            };
            morse
                .lights
                .push(native_fx::emit(&mut commands, name, pose));
        }
    }
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &mut World, result: &mut serde_json::Value) {
    use serde_json::json;
    let glass = world
        .query_filtered::<&Transform, With<Glass>>()
        .iter(world)
        .map(|t| t.translation.to_array())
        .collect::<Vec<_>>();
    if let Ok((state, morse)) = world.query::<(&WorldState, &Morse)>().single(world) {
        result["world"] = json!({"teddies":state.bears.count_ones(),"activated":state.surprise,
            "lava_triggers":state.pits.len(),"lava_point":state.pits.first().map(|pit|pit.trigger.pose.translation.to_array()),
            "burns":state.burns,"burn_remaining":state.player_burn,"burning_deaths":state.explosions,
            "intact_glass":glass,"power_cycle":state.release,"released":state.released,"morse_pulses":morse.pulses
        });
    }
}
