//! Richtofen sends the player to the damaged town in round 115. Searches
//! are per body, while the recovered switch is kept through the return.
use super::super::time_bomb::TimeMachine;
use super::*;

const VICTIS: [&str; 4] = [
    "c_zom_player_farmgirl_fb",
    "c_zom_player_oldman_fb",
    "c_zom_player_reporter_dam_fb",
    "c_zom_player_engineer_fb",
];
const POSES: [&str; 13] = [
    "pb_gen_m_floor_armdown_onback_deathpose",
    "pb_gen_m_floor_armdown_onfront_deathpose",
    "pb_gen_m_floor_armover_onrightside_deathpose",
    "pb_gen_m_floor_armrelaxed_onleftside_deathpose",
    "pb_gen_m_floor_armspread_legaskew_onback_deathpose",
    "pb_gen_m_floor_armspreadwide_legspread_onback_deathpose",
    "pb_gen_m_floor_armstomach_onrightside_deathpose",
    "pb_gen_m_floor_armstretched_onleftside_deathpose",
    "pb_gen_m_wall_armcraddle_leanleft_deathpose",
    "pb_gen_m_wall_legin_armcraddle_hunchright_deathpose",
    "pb_gen_m_wall_legspread_armdown_leanleft_deathpose",
    "pb_gen_m_floor_armsopen_onback_deathpose",
    "pb_gen_m_floor_armstomach_onback_deathpose",
];

#[derive(Default, Resource)]
pub(super) struct Hunt {
    active: bool,
    searched: usize,
    found: bool,
    trips: u32,
}
#[derive(Component)]
pub(super) struct Search {
    #[cfg(feature = "dev-tools")]
    site: u32,
    #[cfg(feature = "dev-tools")]
    clip: &'static str,
}
#[derive(Component)]
pub(super) struct Switch;

pub(super) fn setup(mut commands: Commands, game: Res<GameDefinition>, mut state: ResMut<Hunt>) {
    *state = default();
    commands.spawn((
        SessionEntity,
        Switch,
        game.site("guillotine_trigger").pose,
        UseSite::new("").disabled(),
    ));
}

pub(super) fn search(
    mut commands: Commands,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    mut session: ResMut<Session>,
    mut quest: ResMut<Quest>,
    mut voices: ResMut<Dialogue>,
    mut state: ResMut<Hunt>,
    mut machine: ResMut<TimeMachine>,
    mut inventory: ResMut<Assembly>,
    mut corpses: Query<(Entity, &mut UseSite), With<Search>>,
    mut install: Query<(Entity, &Transform, &mut UseSite), (With<Switch>, Without<Search>)>,
    players: Query<(Entity, &Player, &Transform)>,
    mut uses: MessageReader<Activated>,
    spatial: SpatialQuery,
    sensors: crate::environment::SceneSensors,
    vision: Res<BuriedVision>,
) {
    if quest.stage != Stage::TimeBomb || quest.maxis() {
        return;
    }
    let Ok((owner, player, pose)) = players.single() else {
        return;
    };
    let Ok((socket, lever, mut prompt)) = install.single_mut() else {
        return;
    };
    if machine.future > 0. && !state.active {
        state.active = true;
        state.trips += 1;
        state.searched = 0;
        let mut models = VICTIS;
        let mut locations = game
            .sites
            .named("sq_tpo_corpse_spawn_location")
            .collect::<Vec<_>>();
        crate::economy::source_shuffle(&mut models, &mut session);
        crate::economy::source_shuffle(&mut locations, &mut session);
        for (spot, model) in locations.into_iter().zip(models) {
            let mut location = spot.pose;
            let start = location.translation + Vec3::Y * 10. * INCH;
            if let Some(hit) = spatial.cast_ray_predicate(
                start,
                Dir3::NEG_Y,
                310. * INCH,
                false,
                &crate::environment::solids([owner]),
                &|hit| !sensors.contains(hit),
            ) {
                location.translation = start - Vec3::Y * hit.distance;
            }
            let entity = prop(&mut commands, &game, &server, model, location);
            let index: usize = spot
                .get("script_noteworthy")
                .trim_start_matches("deadpose_")
                .parse()
                .expect("Buried corpse pose");
            let clip = POSES[index - 1];
            let mut animation = ScriptAnimation::default();
            animation.play(clip, false);
            let mut site = UseSite::new("search the body");
            site.seconds = 31. * 0.05;
            site.reach = (32. + 40.) * INCH;
            site.offset = location.rotation.inverse() * (start - location.translation);
            commands.entity(entity).insert((
                animation,
                site,
                Search {
                    #[cfg(feature = "dev-tools")]
                    site: spot.id,
                    #[cfg(feature = "dev-tools")]
                    clip,
                },
            ));
        }
        voices.delay = 2.;
        voices.stage(Side::Richtofen, &["step8_3"]);
    }
    if state.active && machine.future <= 0. {
        state.active = false;
        for (e, _) in &corpses {
            commands.entity(e).try_despawn();
        }
        voices.stage(Side::Richtofen, &["step8_6"]);
    }
    let available = state.found && !vision.noir && inventory.carrying(Recipe::Tpo);
    if available != prompt.enabled {
        if available {
            prompt.prompt("install the switch", motion::wait(3.));
        } else {
            prompt.enabled = false;
        }
    }
    for &Activated(e) in uses.read() {
        if e == socket && available && inventory.attach(Recipe::Tpo) {
            machine.future_ready = false;
            prompt.enabled = false;
            sound(&mut commands, "zmb_buildable_complete", lever.translation);
            quest.enter(Stage::Puzzle);
            break;
        }
        if !state.active {
            continue;
        }
        let Ok((_, mut site)) = corpses.get_mut(e) else {
            continue;
        };
        if !site.enabled {
            continue;
        }
        site.enabled = false;
        let chance = [1, 15, 33, 100][state.searched];
        state.searched += 1;
        // Preserve the strict comparison in item_is_on_corpse, including
        // the small chance of a failed search on the fourth body.
        if session.random() % 100 > 100 - chance && !state.found {
            state.found = true;
            receive(
                &mut commands,
                &game,
                &server,
                &mut inventory,
                Recipe::Tpo,
                feet(player, pose),
            );
        } else {
            sound(&mut commands, "zmb_sq_bell_no", pose.translation);
        }
    }
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &mut World, result: &mut serde_json::Value) {
    let hunt = world.resource::<Hunt>();
    result["search"] = serde_json::json!({"active":hunt.active,"found":hunt.found,"trips":hunt.trips,"searched":hunt.searched,
        "volume":world.resource::<GameDefinition>().site("sq_tpo_timebomb_volume").pose.translation});
    result["search"]["bodies"]=serde_json::json!(world.query::<(Entity,&Transform,&Search,&UseSite)>().iter(world)
       .map(|(e,t,s,u)|serde_json::json!({"entity":e.to_bits(),"site":s.site,"position":t.transform_point(u.offset),"clip":s.clip,"available":u.enabled})).collect::<Vec<_>>());
}
