use super::*;

const LAMPS: [&str; 9] = [
    "light_01", "light_02", "light_03", "light_04", "light_05", "light_06", "light_07", "light_08",
    "light_09",
];
const YELLOW: &str = "maps/zombie_buried/fx_buried_sq_bulb_yellow";
const GREEN: &str = "maps/zombie_buried/fx_buried_sq_bulb_green";

#[derive(Component)]
pub(super) struct Board;
#[derive(Component)]
pub(super) struct Bell {
    index: usize,
    cooldown: f32,
}
#[derive(Component)]
pub(super) struct Lever {
    id: usize,
    base: Transform,
    #[cfg(feature = "dev-tools")]
    name: String,
    flip: Option<usize>,
}

#[derive(Default, Resource)]
pub(super) struct Panel {
    ready: bool,
    near: bool,
    lights: [Option<Entity>; 9],
    effects: [Option<Entity>; 9],
    order: [usize; 9],
    delay: f32,
    active: bool,
    timer: f32,
    correct: usize,
    attempts: u32,
    wrong: u32,
    timeouts: u32,
}
#[derive(Default, Resource)]
pub(super) struct Maze {
    ready: bool,
    changed: usize,
    wait: bool,
    near: bool,
    order: [usize; 4],
    flips: usize,
    correct: usize,
    check: f32,
    attempts: u32,
    blockers: Vec<(u8, Transform)>,
}

pub(super) fn setup(
    mut commands: Commands,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    mut panel: ResMut<Panel>,
    mut maze: ResMut<Maze>,
) {
    let board = game
        .site("zm_sq_lightboard")
        .spawn(&mut commands, &game, &server);
    let mut trigger = UseSite::new("start the bell puzzle").disabled();
    trigger.reach = 56. * INCH;
    commands.entity(board).insert((Board, trigger));
    *panel = Panel {
        order: std::array::from_fn(|i| i),
        ..default()
    };
    for (i, &joint) in LAMPS.iter().enumerate() {
        let e = commands.spawn((SessionEntity, Transform::IDENTITY)).id();
        anchor(&mut commands, board, joint, e);
        panel.lights[i] = Some(e);
    }
    for s in game.sites.named("sq_bp_button") {
        let e = s.spawn(&mut commands, &game, &server);
        let index = LAMPS
            .iter()
            .position(|k| *k == s.get("script_string"))
            .expect("bell tag");
        let mut trigger = UseSite::new("ring the bell").disabled();
        trigger.reach = 56. * INCH;
        trigger.offset.y = 2. * INCH;
        commands.entity(e).insert((
            Bell {
                index,
                cooldown: 0.,
            },
            trigger,
        ));
    }
    *maze = Maze {
        order: [0, 1, 2, 3],
        blockers: game
            .sites
            .named("maze_blocker")
            .map(|b| {
                (
                    b.get("script_noteworthy")
                        .trim_start_matches("blocker_")
                        .parse()
                        .unwrap(),
                    b.pose,
                )
            })
            .collect(),
        ..default()
    };
    for (id, s) in game.sites.named("sq_maze_lever").enumerate() {
        let e = s.spawn(&mut commands, &game, &server);
        let name = s.model().rsplit('_').next().unwrap().to_string();
        let mut prompt = UseSite::new(format!("flip the {name} switch")).disabled();
        prompt.reach = 56. * INCH;
        prompt.offset = Vec3::NEG_X * 8. * INCH;
        commands.entity(e).insert((
            Lever {
                id,
                base: s.pose,
                #[cfg(feature = "dev-tools")]
                name,
                flip: None,
            },
            prompt,
            Visibility::Hidden,
            ScriptAnimation::default(),
        ));
    }
}

impl Panel {
    fn set(&mut self, commands: &mut Commands, index: usize, effect: Option<&'static str>) {
        if let Some(e) = self.effects[index].take() {
            native_fx::stop(commands, e);
        }
        if let Some(fx) = effect
            && let Some(socket) = self.lights[index]
        {
            self.effects[index] =
                Some(native_fx::attach(commands, fx, socket, Transform::IDENTITY));
        }
    }
    fn stop(&mut self, commands: &mut Commands) {
        for i in 0..9 {
            self.set(commands, i, None);
        }
        self.active = false;
        self.delay = 0.25;
        self.timer = 0.;
    }
}

pub(super) fn bells(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut quest: ResMut<Quest>,
    mut voices: ResMut<Dialogue>,
    mut session: ResMut<Session>,
    mut panel: ResMut<Panel>,
    mut uses: MessageReader<Activated>,
    players: Query<&Transform, With<Player>>,
    mut boards: Query<(Entity, &Transform, &mut UseSite), With<Board>>,
    mut buttons: Query<(&Transform, &mut UseSite, &mut Bell), Without<Board>>,
) {
    if quest.stage != Stage::Puzzle || !quest.maxis() {
        return;
    }
    let Ok((board, pose, mut trigger)) = boards.single_mut() else {
        return;
    };
    if !panel.ready {
        panel.ready = true;
        voices.stage(Side::Maxis, &["ip_0", "ip_1"]);
    }
    if !panel.near
        && players
            .single()
            .is_ok_and(|p| p.translation.distance_squared(pose.translation) < (128. * INCH).powi(2))
    {
        panel.near = true;
        voices.say(Side::Maxis, "ip_2");
        voices.say(Side::Maxis, "ip_3");
    }
    let dt = time.delta_secs();
    panel.delay = (panel.delay - dt).max(0.);
    if panel.active {
        if panel.timer > 0. {
            panel.timer -= dt;
            if panel.timer <= 0. {
                panel.timeouts += 1;
                panel.stop(&mut commands);
            }
        } else if panel.delay <= 0. {
            panel.timer = 10.;
            let lamp = panel.order[panel.correct];
            panel.set(&mut commands, lamp, Some(YELLOW));
        }
    }
    trigger.enabled = !panel.active && panel.delay <= 0.;
    for (_, mut site, mut bell) in &mut buttons {
        if bell.cooldown > 0. {
            bell.cooldown = (bell.cooldown - dt).max(0.);
            if bell.cooldown <= 0. && !panel.active {
                panel.set(&mut commands, bell.index, None);
            }
        }
        site.enabled = bell.cooldown <= 0.;
    }
    for &Activated(e) in uses.read() {
        if e == board && trigger.enabled {
            trigger.enabled = false;
            panel.active = true;
            panel.correct = 0;
            panel.attempts += 1;
            panel.timer = 0.;
            panel.delay = 0.1;
            crate::economy::source_shuffle(&mut panel.order, &mut session);
            continue;
        }
        let Ok((spot, mut site, mut bell)) = buttons.get_mut(e) else {
            continue;
        };
        if !site.enabled {
            continue;
        }
        bell.cooldown = 1.;
        site.enabled = false;
        if panel.active && panel.timer > 0. && panel.order[panel.correct] == bell.index {
            sound(&mut commands, "zmb_sq_bell_yes", spot.translation);
            panel.set(&mut commands, bell.index, Some(GREEN));
            panel.correct += 1;
            panel.timer = 0.;
            panel.delay = 0.1;
            if panel.correct == 9 {
                for (_, mut site, _) in &mut buttons {
                    site.enabled = false;
                }
                panel.stop(&mut commands);
                quest.enter(Stage::Sharpshooter);
                voices.stage(Side::Maxis, &["ip_4"]);
                break;
            }
        } else {
            sound(&mut commands, "zmb_sq_bell_no", spot.translation);
            if panel.active && panel.timer > 0. {
                panel.wrong += 1;
                panel.stop(&mut commands);
            }
            panel.set(&mut commands, bell.index, Some(YELLOW));
        }
    }
}

impl Maze {
    fn pose(&self, lever: &Lever, gates: &[u8], session: &mut Session) -> Transform {
        let Some(&number) = gates.get(lever.id) else {
            return lever.base;
        };
        let Some((_, pose)) = self.blockers.iter().find(|(id, _)| *id == number) else {
            return lever.base;
        };
        let flip = if session.random() % 2 == 0 { 1. } else { -1. };
        let right = pose.rotation * Vec3::Z * flip;
        Transform::from_translation(pose.translation + (Vec3::Y * 48. + right * 2.) * INCH)
            .with_rotation(
                pose.rotation * Quat::from_rotation_y(flip * std::f32::consts::FRAC_PI_2),
            )
    }
}

pub(super) fn levers(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut quest: ResMut<Quest>,
    mut voices: ResMut<Dialogue>,
    mut session: ResMut<Session>,
    mut state: ResMut<Maze>,
    layout: Res<layout::Layout>,
    access: Res<ZoneAccess>,
    mut uses: MessageReader<Activated>,
    mut levers: Query<(
        &mut Lever,
        &mut Transform,
        &mut UseSite,
        &mut ScriptAnimation,
        &mut Visibility,
    )>,
) {
    if quest.stage != Stage::Puzzle || quest.maxis() {
        return;
    }
    let (changes, gates) = layout.maze_gates();
    let inside = access.occupied.iter().any(|z| z.0 == "zone.maze");
    if !state.ready {
        state.ready = true;
        state.changed = if inside { changes } else { usize::MAX };
        crate::economy::source_shuffle(&mut state.order, &mut session);
        voices.stage(Side::Richtofen, &["ip_0", "ip_1", "ip_2", "ip_3"]);
    }
    if inside && !state.near {
        state.near = true;
        voices.say(Side::Richtofen, "ip_4");
    }
    if state.changed != changes {
        state.changed = changes;
        if state.wait {
            state.flips = 0;
            state.wait = false;
            state.correct = 0;
            state.check = 1.;
        }
        for (mut lever, mut pose, mut site, mut clip, mut visibility) in &mut levers {
            *pose = state.pose(&lever, gates, &mut session);
            *visibility = Visibility::Inherited;
            if state.flips == 0 {
                clip.play(
                    if lever.flip.is_some() {
                        "o_zombie_maze_switch_up"
                    } else {
                        "o_zombie_maze_switch_neutral"
                    },
                    false,
                );
                lever.flip = None;
                site.enabled = true;
            }
        }
    }
    if state.wait {
        return;
    }
    for &Activated(e) in uses.read() {
        let Ok((mut lever, pose, mut site, mut clip, _)) = levers.get_mut(e) else {
            continue;
        };
        if !site.enabled || lever.flip.is_some() {
            continue;
        }
        site.enabled = false;
        clip.play("o_zombie_maze_switch_down", false);
        lever.flip = Some(state.flips);
        state.flips += 1;
        sound(&mut commands, "zmb_sq_maze_switch", pose.translation);
    }
    state.check -= time.delta_secs();
    if state.check > 0. {
        return;
    }
    state.check += 1.;
    if state.flips < 4 {
        return;
    }
    state.attempts += 1;
    state.correct = 0;
    for (lever, pose, _, _, _) in &levers {
        if lever.flip == Some(state.order[lever.id]) {
            state.correct += 1;
            native_fx::emit(&mut commands, SPARK, *pose);
            sound(&mut commands, "zmb_sq_maze_correct_spark", pose.translation);
        }
    }
    if state.correct == 4 {
        voices.stage(Side::Richtofen, &["ip_5", "ip_6", "ip_7"]);
        quest.enter(Stage::Sharpshooter);
    } else {
        state.wait = true;
    }
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &mut World, result: &mut serde_json::Value) {
    let panel = world.resource::<Panel>();
    result["bells"] = serde_json::json!({"attempts":panel.attempts,"correct":panel.correct,"active":panel.active,
        "light":if panel.active&&panel.timer>0.{Some(panel.order[panel.correct]+1)}else{None},"time_left":panel.timer,
        "errors":panel.wrong,"timeouts":panel.timeouts});
    result["bells"]["buttons"]=serde_json::json!(world.query::<(Entity,&Bell,&Transform)>().iter(world)
        .map(|(e,b,t)|serde_json::json!({"entity":e.to_bits(),"light":b.index+1,"position":t.translation})).collect::<Vec<_>>());
    let maze = world.resource::<Maze>();
    let order = maze.order;
    result["switches"] = serde_json::json!({"attempts":maze.attempts,"correct":maze.correct,"flips":maze.flips,"reset_pending":maze.wait});
    result["switches"]["levers"]=serde_json::json!(world.query::<(Entity,&Lever,&Transform,&UseSite)>().iter(world)
        .map(|(e,l,t,u)|serde_json::json!({"entity":e.to_bits(),"name":l.name,"position":t.transform_point(u.offset),"order":order[l.id],"flip":l.flip})).collect::<Vec<_>>());
}
