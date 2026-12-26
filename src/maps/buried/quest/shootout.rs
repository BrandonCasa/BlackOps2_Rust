//! The fountain starts all four firing positions together. A solo player
//! can also take each position in turn, with the same targets, spawn
//! frames, movement and miss rules. A miss invalidates the entire attempt.
use super::*;

const TARGET: &str = "p6_zm_bu_target";
const SPAWN: &str = "maps/zombie_buried/fx_buried_time_bomb_spawn";
const LANE_NAMES: [&str; 4] = ["jail", "courthouse", "saloon", "mansion"];
const ALL: u8 = 0b1111;

#[derive(Clone)]
struct Spot {
    source: usize,
    lane: usize,
    end: Vec3,
}

#[derive(Component)]
pub(super) struct Coin {
    separate: bool,
}
#[derive(Component)]
pub(super) struct Station(usize);
#[derive(Component)]
pub(super) struct Target {
    #[cfg(feature = "dev-tools")]
    spot: usize,
    start: Transform,
    end: Vec3,
    age: f32,
    folded: Option<f32>,
}
#[derive(Resource, Default)]
pub(super) struct Gallery {
    spots: Vec<Spot>,
    schedule: Vec<(f32, usize)>,
    shape: Option<Collider>,
    totals: [u32; 4],
    attempts: u32,
    solo: bool,
    active: u8,
    cleared: u8,
    hits: u32,
    misses: u32,
    spawned: u32,
    elapsed: f32,
    cursor: usize,
    accepted: u32,
}

fn lane(p: Vec3) -> usize {
    if p.x > 50. {
        3
    } else if p.z > 20. {
        2
    } else if p.x >= 0. {
        1
    } else {
        0
    }
}

pub(super) fn setup(
    mut commands: Commands,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    mut gallery: ResMut<Gallery>,
) {
    *gallery = Gallery {
        shape: Some(
            game.mover_shapes
                .collider(TARGET, |_| true)
                .expect("native Sharpshooter target"),
        ),
        ..default()
    };
    let mut groups: [Vec<usize>; 40] = std::array::from_fn(|_| Vec::new());
    for (source, spot) in game
        .sites
        .iter()
        .enumerate()
        .filter(|(_, s)| s.get("script_noteworthy") == "otw_target_spot")
    {
        let index = gallery.spots.len();
        let start = spot.pose.translation;
        let end = if spot.get("target").is_empty() {
            start
        } else {
            game.site(spot.get("target")).pose.translation
        };
        let lane = lane(start);
        gallery.spots.push(Spot { source, lane, end });
        for second in spot.get("script_string").split_whitespace() {
            groups[second.parse::<usize>().expect("target spawn second")].push(index);
            gallery.totals[lane] += 1;
        }
    }
    let mut elapsed = 0.;
    for group in groups {
        // ows_targets_spawn yields a network frame for each sign, including
        // signs appearing together in the 13-target final volley.
        for index in group {
            elapsed += 0.05;
            gallery.schedule.push((elapsed, index));
        }
        elapsed += 1.;
    }
    let fountain = game.site("sq_ows_fountain").pose;
    for separate in [false, true] {
        let mut site = UseSite::new(if separate {
            "toss a coin for solo shooting lanes"
        } else {
            "toss a coin for Sharpshooter"
        })
        .disabled();
        site.reach = 95. * INCH;
        site.offset = Vec3::new(if separate { 24. } else { -24. }, 16., 0.) * INCH;
        commands.spawn((SessionEntity, Coin { separate }, fountain, site));
    }
    // The lowest target of a lane can be inside a second-floor window.
    // Start solo attempts on the four sightlines instead. Each position
    // has a clear view of every target in its group.
    let lines = [
        (Vec3::new(-16., -0.4, -5.), Vec3::Z),
        (Vec3::new(15., -0.58, -9.), Vec3::NEG_X),
        (Vec3::new(21., 1.19, 47.), Vec3::Z),
        (Vec3::new(48., 0.037, -22.), Vec3::NEG_X),
    ];
    for (i, (point, facing)) in lines.into_iter().enumerate() {
        let pose = Transform::from_translation(point)
            .with_rotation(Quat::from_rotation_arc(Vec3::X, facing));
        let e = prop(&mut commands, &game, &server, TARGET, pose);
        let mut site =
            UseSite::new(format!("start the {} shooting lane", LANE_NAMES[i])).disabled();
        site.reach = 95. * INCH;
        site.offset = Vec3::Y * 28. * INCH;
        commands
            .entity(e)
            .insert((Station(i), site, Visibility::Hidden));
    }
}

impl Gallery {
    fn begin(&mut self, mask: u8) {
        self.active = mask;
        self.attempts += 1;
        self.hits = 0;
        self.misses = 0;
        self.spawned = 0;
        self.elapsed = 0.;
        self.cursor = 0;
    }
    fn total(&self) -> u32 {
        self.totals
            .iter()
            .enumerate()
            .filter_map(|(i, &n)| (self.active & (1 << i) != 0).then_some(n))
            .sum()
    }
}

pub(super) fn start(
    mut commands: Commands,
    quest: Res<Quest>,
    mut gallery: ResMut<Gallery>,
    mut uses: MessageReader<Activated>,
    mut coins: Query<(&Coin, &Transform, &mut UseSite)>,
    mut stations: Query<(&Station, &mut UseSite, &mut Visibility), Without<Coin>>,
) {
    if quest.stage != Stage::Sharpshooter {
        return;
    }
    if gallery.active == 0 {
        for &Activated(e) in uses.read() {
            if let Ok((coin, t, site)) = coins.get(e)
                && site.enabled
            {
                sound(&mut commands, "zmb_sq_coin_toss", t.translation);
                gallery.solo = coin.separate;
                if !coin.separate {
                    gallery.begin(ALL);
                }
                break;
            }
            if let Ok((station, site, _)) = stations.get(e)
                && site.enabled
                && gallery.solo
            {
                gallery.begin(1 << station.0);
                break;
            }
        }
    }
    for (coin, _, mut site) in &mut coins {
        let enabled = gallery.active == 0 && (!gallery.solo || !coin.separate);
        if enabled != site.enabled {
            site.enabled = enabled;
        }
    }
    for (station, mut site, mut visibility) in &mut stations {
        let enabled =
            gallery.active == 0 && gallery.solo && gallery.cleared & (1 << station.0) == 0;
        if enabled != site.enabled {
            site.enabled = enabled;
            *visibility = if enabled {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
        }
    }
}

pub(super) fn play(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    mut quest: ResMut<Quest>,
    mut gallery: ResMut<Gallery>,
    mut shots: MessageReader<EnvironmentalHit>,
    mut targets: Query<(Entity, &mut Target, &mut Transform, &mut TriggerState)>,
    players: Query<Entity, With<Player>>,
    mut profile: ResMut<Profile>,
) {
    if gallery.active == 0 {
        return;
    }
    let dt = time.delta_secs();
    gallery.elapsed += dt;
    while let Some(&(at, index)) = gallery.schedule.get(gallery.cursor) {
        if at > gallery.elapsed {
            break;
        }
        gallery.cursor += 1;
        let spot = &gallery.spots[index];
        if gallery.active & (1 << spot.lane) == 0 {
            continue;
        }
        let site = &game.sites[spot.source];
        let e = prop(&mut commands, &game, &server, TARGET, site.pose);
        commands.entity(e).insert((
            damage_shape(site.pose, gallery.shape.as_ref().unwrap().clone(), site),
            Target {
                #[cfg(feature = "dev-tools")]
                spot: index,
                start: site.pose,
                end: spot.end,
                age: gallery.elapsed - at,
                folded: None,
            },
        ));
        native_fx::emit(&mut commands, SPAWN, site.pose);
        sound(&mut commands, "zmb_sq_target_spawn", site.pose.translation);
        gallery.spawned += 1;
    }
    for hit in shots.read() {
        let Ok((_, mut target, pose, mut trigger)) = targets.get_mut(hit.target) else {
            continue;
        };
        if target.folded.is_some() || !players.contains(hit.attacker) || hit.amount == 0 {
            continue;
        }
        target.folded = Some(0.);
        trigger.enabled = false;
        sound(&mut commands, "zmb_sq_target_hit", pose.translation);
        gallery.hits += 1;
    }
    for (e, mut target, mut pose, mut trigger) in &mut targets {
        if let Some(elapsed) = target.folded {
            let t = elapsed + dt;
            let ramp = Motion::new(0.15, 0.05, 0.05).sample(t);
            pose.rotation =
                target.start.rotation * Quat::from_rotation_z(std::f32::consts::FRAC_PI_2 * ramp);
            target.folded = Some(t);
            if t >= 0.15 {
                commands.entity(e).despawn();
            }
            continue;
        }
        target.age += dt;
        pose.translation = target
            .start
            .translation
            .lerp(target.end, Motion::new(4., 0.05, 0.05).sample(target.age));
        if target.age >= 4. {
            trigger.enabled = false;
            target.folded = Some(0.);
            gallery.misses += 1;
            sound(&mut commands, "zmb_sq_target_flip", pose.translation);
        }
    }
    if gallery.elapsed < 40. + 0.05 * gallery.schedule.len() as f32 {
        return;
    }
    let success =
        gallery.misses == 0 && gallery.hits == gallery.total() && gallery.spawned == gallery.hits;
    if let Ok(owner) = players.single() {
        audio::emit(
            &mut commands,
            if success {
                "zmb_sq_target_success"
            } else {
                "zmb_sq_target_fail"
            },
            SoundSource::attached(owner),
        );
    }
    if success {
        gallery.cleared |= gallery.active;
        gallery.accepted = gallery
            .totals
            .iter()
            .enumerate()
            .filter_map(|(i, &n)| (gallery.cleared & (1 << i) != 0).then_some(n))
            .sum();
    }
    gallery.active = 0;
    if gallery.cleared == ALL {
        let side = quest.side.unwrap();
        quest.enter(Stage::Complete);
        profile.complete(MapId::Buried, side);
        quest.light(&mut commands, &game, side, false);
    }
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &mut World, result: &mut serde_json::Value) {
    let gallery = world.resource::<Gallery>();
    let available = matches!(
        world.resource::<Quest>().stage,
        Stage::Sharpshooter | Stage::Complete
    );
    result["gallery"] = serde_json::json!({"active":gallery.active,"solo":gallery.solo,"cleared":gallery.cleared,"verified":gallery.accepted,
        "expected":gallery.total(),"lanes":LANE_NAMES,"totals":gallery.totals,"attempts":gallery.attempts,
        "spawned":gallery.spawned,"hits":gallery.hits,"misses":gallery.misses,"elapsed":gallery.elapsed,
        "schedule":gallery.schedule.iter().take(if available { gallery.schedule.len() } else { 0 }).map(|(t,i)|{
            let spot=&gallery.spots[*i];
            let pose=world.resource::<GameDefinition>().sites[spot.source].pose;
            serde_json::json!({"time":t,"lane":spot.lane,"index":i,"facing":pose.rotation*Vec3::X,
                "position":pose.translation+pose.rotation*Vec3::Y*28.*INCH,"end":spot.end+pose.rotation*Vec3::Y*28.*INCH})
        }).collect::<Vec<_>>()
    });
    result["gallery"]["targets"]=serde_json::json!(world.query::<(Entity,&Target,&Transform)>().iter(world)
        .filter(|(_,s,_)|s.folded.is_none()).map(|(e,s,t)|serde_json::json!({"entity":e.to_bits(),"index":s.spot,
            "time_left":4.-s.age,"position":t.translation+t.rotation*Vec3::Y*28.*INCH,"facing":t.rotation*Vec3::X
        })).collect::<Vec<_>>());
}
