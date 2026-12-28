use super::*;

fn point(x: f32) -> Vec3 {
    Vec3::X * x
}

#[test]
fn world_objectives_rest_on_the_floor_and_carried_flags_stay_upright() {
    let teams = ["seals", "pla"];
    let mut flags = arena(Mode::CaptureTheFlag);
    flags.tick(0.1, &[here(0, 10.)]);
    let carried = flags.prop(1, Some(1), teams).unwrap();
    for yaw in [0., 1., -1., std::f32::consts::PI] {
        let (origin, rotation) = carried.placement(0., Some((Vec3::Y * 0.9, yaw, 1.8)));
        let forward = bevy::prelude::Quat::from_rotation_y(yaw) * Vec3::NEG_Z;
        assert!(origin.dot(forward) < -0.2);
        assert!((rotation * Vec3::NEG_X).y > 0.99);
    }
    let search = arena(Mode::SearchAndDestroy);
    let (case, _) = search.prop(2, Some(0), teams).unwrap().placement(0., None);
    let mut hq = arena(Mode::Headquarters);
    hq.tick(30., &[]);
    let (radio, _) = hq.prop(0, Some(0), teams).unwrap().placement(0., None);
    // Check local mesh minima against the site origin plus its one-unit clearance.
    assert!((case.y - 0.273 + 0.0254).abs() < 0.01);
    assert!((radio.y - 0.444 + 0.0254).abs() < 0.01);
}

#[test]
fn flag_models_follow_factions_capture_state_and_the_viewer() {
    let factions = ["fbi", "pmc"];
    let mut ctf = arena(Mode::CaptureTheFlag);
    assert_eq!(
        ctf.prop(1, Some(0), factions).unwrap().model,
        "mp_flag_axis_2"
    );
    ctf.tick(0.1, &[here(0, 10.)]);
    assert!(ctf.prop(1, Some(0), factions).is_none());
    let captured = ctf.prop(1, Some(1), factions).unwrap();
    assert_eq!(captured.model, "mp_flag_axis_2_carry");
    assert_eq!(captured.carrier, Some(0));
    let mut neutral = arena(Mode::OneFlag);
    assert_eq!(neutral.prop_count(), 3);
    assert_eq!(
        neutral.prop(0, None, factions).unwrap().model,
        "mp_flag_neutral"
    );
    neutral.tick(0.1, &[here(0, 0.)]);
    assert_eq!(
        neutral.prop(0, None, factions).unwrap().model,
        "mp_flag_allies_2_carry"
    );
    neutral.tick(0.1, &[here(0, 10.)]);
    assert!(neutral.prop(0, None, factions).is_none());
    let goal = neutral.prop(1, None, factions).unwrap();
    assert_eq!(goal.position, point(-10.));
    assert!(goal.yaw.is_finite());
    assert_eq!(goal.model, "mp_flag_allies_2");
}

#[test]
fn model_visibility_tracks_loose_bombs_and_friendly_tags() {
    let teams = ["seals", "pla"];
    let mut sd = arena(Mode::SearchAndDestroy);
    assert!(sd.prop(0, Some(0), teams).is_none());
    assert!(sd.prop(2, Some(0), teams).is_some());
    sd.tick(0.1, &[here(0, -10.)]);
    assert!(sd.prop(2, Some(1), teams).is_none());
    sd.tick(6., &[here(0, 0.)]);
    assert_eq!(
        sd.prop(0, Some(1), teams).unwrap().model,
        "prop_suitcase_bomb"
    );
    assert!(sd.prop(2, Some(1), teams).is_none());
    let mut hq = arena(Mode::Headquarters);
    assert!(hq.prop(0, Some(0), teams).is_none());
    hq.tick(30.0, &[]);
    assert_eq!(
        hq.prop(0, Some(0), teams).unwrap().model,
        "t6_wpn_supply_drop_hq"
    );
    let mut kc = arena(Mode::KillConfirmed);
    assert!(kc.kill(Some(0), 1, Vec3::ZERO, KillCause::Gun));
    assert_eq!(kc.prop(0, Some(0), teams).unwrap().model, "p6_dogtags");
    assert_eq!(
        kc.prop(0, Some(1), teams).unwrap().model,
        "p6_dogtags_friend"
    );
}

fn here(id: u32, x: f32) -> Presence {
    Presence {
        id,
        position: point(x),
        interacting: true,
    }
}

fn arena(mode: Mode) -> MatchRules {
    let sites = [
        ("dom_a", -10.),
        ("dom_b", 0.),
        ("dom_c", 10.),
        ("hill", 0.),
        ("hill", 10.),
        ("hq", 0.),
        ("hq", 10.),
        ("ctf_0", -10.),
        ("ctf_1", 10.),
        ("bomb_a", 0.),
        ("bomb_b", 10.),
        ("sd_bomb", -10.),
        ("dem_a", 0.),
        ("dem_b", 10.),
        ("dem_overtime", 5.),
    ]
    .map(|(kind, x)| Site {
        kind: kind.into(),
        position: point(x),
        ..Site::default()
    });
    MatchRules::validate_sites(mode, &sites).unwrap();
    let mut rules = MatchRules::new(mode, &sites);
    assert!(rules.join(0, 0));
    assert!(rules.join(1, 1));
    rules
}

fn frag(game: &mut MatchRules, killer: u32, victim: u32) {
    assert!(game.kill(Some(killer), victim, Vec3::ZERO, KillCause::Gun));
}

fn next_round(game: &mut MatchRules) {
    assert_eq!(game.phase, Phase::Intermission);
    assert!(!game.can_respawn(1));
    game.tick(5., &[]);
    assert_eq!(game.phase, Phase::Playing);
    for id in [0, 1] {
        assert!(game.respawn(id));
    }
}

#[test]
fn snapshots_preserve_mode_hud_and_loadout_without_server_state() {
    for mode in Mode::ALL {
        let mut game = arena(mode);
        game.tick(1., &[here(0, 0.)]);
        let wire = serde_json::to_vec(&game).unwrap();
        let client: MatchRules = serde_json::from_slice(&wire).unwrap();
        assert_eq!(game.match_id, client.match_id);
        assert_eq!(game.settings, client.settings);
        assert_eq!(game.weapon(0), client.weapon(0));
        assert_eq!(game.target(0, Vec3::ZERO), client.target(0, Vec3::ZERO));
        assert_eq!(game.hint(0), client.hint(0));
        assert_eq!(game.leaderboard(), client.leaderboard());
        assert!(client.clock.sites.is_empty());
    }
}

#[test]
fn deathmatch_filters_friendly_fire_duplicate_deaths_and_postgame_events() {
    let mut game = arena(Mode::TeamDeathmatch);
    game.settings.score_limit = 2;
    game.join(2, 0);
    assert!(!game.can_damage(Some(0), 2));
    assert!(!game.kill(Some(0), 2, Vec3::ZERO, KillCause::Gun));
    game.assist(2, 25);
    frag(&mut game, 0, 1);
    assert!(!game.kill(Some(0), 1, Vec3::ZERO, KillCause::Gun));
    assert_eq!(game.players[&2].assists, 1);
    assert_eq!(game.scores[0], 1);
    assert!(game.respawn(1));
    assert!(!game.respawn(1));
    frag(&mut game, 0, 1);
    assert_eq!(game.phase, Phase::Finished);
    assert_eq!(game.winner, Some(Winner::Team(0)));
    assert!(!game.respawn(1));
    assert!(!game.fire(0));
    assert!(!game.kill(None, 0, Vec3::ZERO, KillCause::Explosive));
}

#[test]
fn a_round_waiting_for_a_replacement_does_not_charge_the_next_players_clock() {
    let mut game = arena(Mode::SearchAndDestroy);
    game.remove_player(1);
    game.check_elimination();
    assert_eq!(game.phase, Phase::Intermission);
    game.tick(25.0, &[]);
    assert_eq!(game.phase, Phase::Playing);
    assert_eq!(game.remaining, 120.0);
    assert_eq!(game.hint(0), "Waiting for opponents");
    assert!(game.join(1, 1));
    game.tick(1.0, &[]);
    assert_eq!(game.remaining, 119.0);
}

#[test]
fn untimed_sharpshooter_keeps_rotating_without_a_finale_bonus() {
    let mode = Mode::Sharpshooter;
    let settings = MatchSettings {
        time_limit: 0,
        score_limit: 100,
        ..mode.defaults()
    };
    let mut game = MatchRules::with_settings(mode, settings, &[]);
    game.join(0, 0);
    game.join(1, 1);
    let first = game.weapon(0);
    game.tick(45.0, &[]);
    assert_ne!(game.weapon(0), first);
    assert_eq!(game.weapon(0), game.weapon(1));
    let copy: MatchRules = serde_json::from_slice(&serde_json::to_vec(&game).unwrap()).unwrap();
    assert_eq!(copy.weapon(0), game.weapon(0));
    assert_eq!(copy.hint(0), game.hint(0));
    frag(&mut game, 0, 1);
    assert_eq!(game.points(0), 10);
}

#[test]
fn flags_without_a_round_cap_end_on_the_configured_score() {
    let mut game = arena(Mode::CaptureTheFlag);
    game.settings.round_limit = 0;
    game.settings.score_limit = 1;
    game.tick(0.1, &[here(0, 10.)]);
    game.tick(0.1, &[here(0, -10.)]);
    assert_eq!(game.winner, Some(Winner::Team(0)));
}

#[test]
fn search_replaces_the_round_clock_with_the_live_fuse() {
    let mut game = arena(Mode::SearchAndDestroy);
    game.tick(110., &[here(0, -10.)]);
    game.tick(5., &[here(0, 0.)]);
    assert_eq!(game.remaining, 45.);
    game.tick(44., &[]);
    assert_eq!(game.remaining, 1.);
    assert_eq!(game.phase, Phase::Playing);
    game.tick(1., &[]);
    assert_eq!(game.scores[0], 1);
}

#[test]
fn demolition_pauses_the_clock_for_a_last_second_plant_and_through_defusal() {
    let mut game = arena(Mode::Demolition);
    game.tick(149., &[]);
    game.tick(2., &[here(0, 0.)]);
    assert_eq!(game.remaining, 1.);
    game.tick(0.5, &[]);
    assert_eq!(game.remaining, 0.5);
    game.tick(5., &[here(0, 0.)]);
    assert!(game.planted());
    game.tick(5., &[here(1, 0.)]);
    assert!(!game.planted());
    assert_eq!(game.remaining, 0.5);
    game.tick(0.5, &[]);
    assert_eq!(game.scores[1], 1);
}

#[test]
fn chamber_preserves_the_starting_bullet_until_a_second_player_joins() {
    let mut game = MatchRules::new(Mode::OneInTheChamber, &[]);
    assert!(game.join(0, 0));
    assert!(!game.fire(0));
    assert_eq!(game.player(0).unwrap().bullets, 1);
    assert!(game.join(1, 0));
    assert!(game.fire(0));
    assert_eq!(game.player(0).unwrap().bullets, 0);
}

#[test]
fn bomb_interaction_exposes_only_the_active_user_to_the_perk_system() {
    let mut game = arena(Mode::Demolition);
    game.tick(1., &[here(0, 0.)]);
    assert!(game.planting_or_defusing(0));
    assert!(!game.planting_or_defusing(1));
    game.tick(4., &[here(0, 0.)]);
    assert!(!game.planting_or_defusing(0));
    game.tick(1., &[here(1, 0.)]);
    assert!(game.planting_or_defusing(1));
    game.tick(0.1, &[]);
    assert!(!game.planting_or_defusing(1));
}

#[test]
fn damage_assists_earn_credit_by_fraction_of_health_taken() {
    let mut game = arena(Mode::TeamDeathmatch);
    for pct in [0, 25, 49, 50, 74, 75, 100] {
        game.damage_assist(0, pct);
    }
    let player = game.player(0).unwrap();
    assert_eq!((player.assists, player.score, player.xp), (6, 200, 300));
}

#[test]
fn free_for_all_counts_kills_and_hardcore_delays_respawns() {
    let mut game = arena(Mode::FreeForAll);
    game.settings.score_limit = 2;
    game.settings.hardcore = true;
    assert!(game.can_damage(Some(0), 1));
    frag(&mut game, 0, 1);
    assert_eq!(game.points(0), 1);
    assert_eq!(game.phase, Phase::Playing);
    game.tick(9.95, &[]);
    assert!(!game.respawn(1));
    game.tick(0.05, &[]);
    assert!(game.respawn(1));
    frag(&mut game, 0, 1);
    assert_eq!(game.winner, Some(Winner::Player(0)));
}

#[test]
fn kill_confirmed_tags_credit_only_the_collecting_team_and_expire() {
    let mode = Mode::KillConfirmed;
    let mut settings = mode.defaults();
    settings.team_count = 3;
    let mut game = MatchRules::with_settings(mode, settings, &[]);
    for id in 0..3 {
        game.join(id, id as u8);
    }
    frag(&mut game, 0, 1);
    assert_eq!(game.scores, [0; 6]);
    game.tick(0.05, &[here(2, 0.)]);
    assert_eq!(game.scores[2], 1);
    assert_eq!(game.players[&0].score, 50);
    game.respawn(1);
    frag(&mut game, 0, 1);
    game.respawn(1);
    game.tick(0.05, &[here(1, 0.)]);
    assert_eq!(game.players[&1].defends, 1);
    frag(&mut game, 0, 1);
    game.tick(30., &[]);
    assert!(game.objectives.is_empty());
    assert_eq!(game.scores, [0, 0, 1, 0, 0, 0]);
}

#[test]
fn domination_contest_freezes_capture_and_halftime_keeps_scores() {
    let mut game = arena(Mode::Domination);
    game.tick(5., &[here(0, 0.)]);
    game.tick(10., &[here(0, 0.), here(1, 0.)]);
    let b = &game.objectives[1];
    assert!(b.contested);
    assert_eq!(b.progress, 0.5);
    game.tick(5., &[here(0, 0.)]);
    assert_eq!(game.objectives[1].owner, Some(0));
    assert_eq!(game.players[&0].captures, 1);
    game.tick(280., &[]);
    assert_eq!(game.scores[0], 56);
    next_round(&mut game);
    assert_eq!(game.scores[0], 56);
    assert!(game.objectives.iter().all(|o| o.owner.is_none()));
    game.tick(300., &[]);
    assert_eq!(game.winner, Some(Winner::Team(0)));
}

#[test]
fn hardpoint_scores_only_uncontested_seconds_inside_exported_bounds() {
    let site = Site {
        kind: "hill".into(),
        half_extents: Some(Vec3::new(3., 1., 1.)),
        ..Site::default()
    };
    let mut game = MatchRules::new(
        Mode::Hardpoint,
        &[
            site,
            Site {
                kind: "hill".into(),
                position: point(10.),
                ..Site::default()
            },
        ],
    );
    game.join(0, 0);
    game.join(1, 1);
    game.tick(2., &[here(0, 3.1)]);
    assert_eq!(game.scores[0], 0);
    game.tick(2., &[here(0, 2.)]);
    game.tick(56., &[here(0, 2.), here(1, 1.)]);
    assert_eq!(game.scores[0], 2);
    assert_eq!(game.objectives[0].position, point(10.));
    game.tick(60., &[here(1, 10.)]);
    assert_eq!(game.scores[1], 60);
    assert_eq!(game.objectives[0].position, Vec3::ZERO);
}

#[test]
fn hq_locks_then_denies_defender_respawns_until_destroyed() {
    let mut game = arena(Mode::Headquarters);
    game.tick(30., &[here(0, 0.)]);
    assert_eq!(game.objectives[0].progress, 0.);
    game.tick(20., &[here(0, 0.)]);
    assert_eq!(game.objectives[0].owner, Some(0));
    frag(&mut game, 1, 0);
    assert!(!game.respawn(0));
    game.tick(20., &[here(1, 0.)]);
    assert!(game.respawn(0));
    assert_eq!(game.scores[0], 20);
    assert_eq!(game.objectives[0].position, point(10.));
}

#[test]
fn hardpoint_requires_a_change_of_control_before_rewarding_the_same_team_again() {
    let mut game = arena(Mode::Hardpoint);
    game.tick(0.5, &[here(0, 0.)]);
    let first = game.player(0).unwrap().clone();
    game.tick(1., &[]);
    assert!(game.objectives[0].owner.is_none());
    game.tick(2., &[here(0, 0.)]);
    let back = game.player(0).unwrap();
    assert_eq!(back.captures, 1);
    assert_eq!(
        (back.score, back.xp, back.streak),
        (first.score, first.xp, first.streak)
    );
    assert_eq!(game.scores[0], 2);
    game.tick(0.5, &[here(1, 0.)]);
    game.tick(0.5, &[here(0, 0.)]);
    let reclaimed = game.player(0).unwrap();
    assert_eq!(reclaimed.captures, 2);
    assert_eq!(reclaimed.score, 400);
    assert_eq!(reclaimed.xp, 450);
}

#[test]
fn ctf_requires_a_home_flag_and_returns_a_dropped_flag() {
    let mut game = arena(Mode::CaptureTheFlag);
    game.tick(0.05, &[here(0, 10.), here(1, -10.)]);
    game.tick(0.05, &[here(0, -10.), here(1, 10.)]);
    assert_eq!(game.scores[0], 0);
    frag(&mut game, 0, 1);
    assert_eq!(game.objectives[0].state, ObjectiveState::Dropped);
    game.tick(0.05, &[here(0, 0.)]);
    assert_eq!(game.players[&0].defends, 2);
    game.tick(0.05, &[here(0, -10.)]);
    assert_eq!(game.scores[0], 1);
    assert!(!game.can_respawn(1));
    game.tick(7.5, &[]);
    assert!(game.respawn(1));
}

#[test]
fn neutral_flag_goes_to_opposing_base_then_locks_for_ten_seconds() {
    let mut game = arena(Mode::OneFlag);
    game.tick(0.05, &[here(0, 0.)]);
    assert_eq!(game.target(0, Vec3::ZERO), Some(point(10.)));
    game.tick(0.05, &[here(0, -10.)]);
    assert_eq!(game.scores[0], 0);
    game.tick(0.05, &[here(0, 10.)]);
    assert_eq!(game.scores[0], 1);
    game.tick(9., &[here(1, 0.)]);
    assert_eq!(game.objectives[0].carrier, None);
    game.tick(1., &[here(1, 0.)]);
    assert_eq!(game.objectives[0].carrier, Some(1));
}

#[test]
fn tied_flag_rounds_switch_sides_and_set_an_overtime_time_to_beat() {
    let mut game = arena(Mode::CaptureTheFlag);
    game.settings.score_limit = 1;
    for id in [0, 1, 1] {
        let home = game.bases[id as usize].x;
        game.tick(1., &[here(id, -home)]);
        game.tick(1., &[here(id, home)]);
        next_round(&mut game);
    }
    assert!(game.overtime);
    assert_eq!(game.round, 4);
    game.tick(2., &[]);
    assert_eq!(game.winner, Some(Winner::Team(1)));
}

#[test]
fn search_requires_the_carrier_and_a_continuous_plant_then_defuse_after_elimination() {
    let mut game = arena(Mode::SearchAndDestroy);
    game.tick(6., &[here(0, 0.)]);
    assert!(!game.planted());
    game.tick(0.05, &[here(0, -10.)]);
    game.tick(4., &[here(0, 0.)]);
    game.tick(0.05, &[]);
    game.tick(1., &[here(0, 0.)]);
    assert!(!game.planted());
    game.tick(4., &[here(0, 0.)]);
    assert!(game.planted());
    frag(&mut game, 1, 0);
    assert_eq!(game.phase, Phase::Playing);
    assert!(!game.respawn(0));
    game.tick(5., &[here(1, 0.)]);
    assert_eq!(game.scores[1], 1);
    next_round(&mut game);
    for _ in 0..2 {
        frag(&mut game, 0, 1);
        next_round(&mut game);
    }
    assert_eq!(game.attacking_team(), 1);
}

#[test]
fn demolition_adds_time_after_one_blast_and_plays_a_neutral_tiebreaker() {
    let mut game = arena(Mode::Demolition);
    game.tick(5., &[here(0, 0.)]);
    game.tick(45., &[]);
    assert_eq!(game.remaining, 265.);
    assert_eq!(
        game.drain_blasts().collect::<Vec<_>>(),
        vec![(Vec3::ZERO, Some(0))]
    );
    game.tick(5., &[here(0, 10.)]);
    game.tick(45., &[]);
    assert_eq!(game.scores[0], 1);
    next_round(&mut game);
    game.tick(5., &[here(1, 0.)]);
    game.tick(5., &[here(1, 10.)]);
    game.tick(45., &[]);
    next_round(&mut game);
    assert!(game.overtime);
    assert_eq!(game.objectives.len(), 1);
    game.tick(5., &[here(1, 5.)]);
    game.tick(45., &[]);
    assert_eq!(game.winner, Some(Winner::Team(1)));
}

#[test]
fn gun_game_melee_sets_back_one_tier_and_twenty_gun_kills_win() {
    let mut game = arena(Mode::GunGame);
    assert_eq!(game.weapon(0), Some("beretta93r_mp"));
    frag(&mut game, 0, 1);
    assert!(game.attachments(0).eq(["dw"]));
    game.respawn(1);
    game.kill(Some(1), 0, Vec3::ZERO, KillCause::Melee);
    assert_eq!(game.players[&1].score, 0);
    assert_eq!(game.weapon(0), Some("beretta93r_mp"));
    game.respawn(0);
    let mut tiers = std::collections::HashSet::new();
    for _ in 0..20 {
        assert!(tiers.insert(game.weapon(0).unwrap()));
        frag(&mut game, 0, 1);
        game.respawn(1);
    }
    assert_eq!(game.winner, Some(Winner::Player(0)));
}

#[test]
fn private_gun_game_sets_keep_their_order_and_serialize_the_selection() {
    let openers = ["beretta93r_mp", "fiveseven_mp", "hk416_mp"];
    for selection in 0..=3 {
        let mut json = serde_json::to_value(Mode::GunGame.defaults()).unwrap();
        json["gun_selection"] = serde_json::json!(selection);
        let settings = serde_json::from_value(json).unwrap();
        let mut game = MatchRules::with_settings(Mode::GunGame, settings, &[]);
        game.join(0, 0);
        game.join(1, 0);
        let opener = game.weapon(0).unwrap();
        if selection == 3 {
            assert!(openers.contains(&opener));
        } else {
            assert_eq!(opener, openers[selection]);
        }
        assert_eq!(opener, game.weapon(1).unwrap());
        let mut seen = std::collections::HashSet::new();
        for _ in 0..19 {
            assert!(seen.insert(game.weapon(0).unwrap()));
            frag(&mut game, 0, 1);
            game.respawn(1);
        }
        assert_eq!(game.weapon(0), Some("knife_ballistic_mp"));
        assert_eq!(
            serde_json::to_value(&game.settings).unwrap()["gun_selection"],
            selection
        );
    }
}

#[test]
fn reusing_a_slot_does_not_transfer_armed_bombs_or_tag_credit() {
    let mut game = arena(Mode::Demolition);
    game.tick(5., &[here(0, 0.)]);
    game.remove_player(0);
    game.join(0, 0);
    game.tick(45., &[]);
    assert_eq!(game.players[&0].score, 0);
    assert_eq!(
        game.drain_blasts().collect::<Vec<_>>(),
        vec![(Vec3::ZERO, None)]
    );

    let mut game = arena(Mode::KillConfirmed);
    game.join(2, 0);
    frag(&mut game, 0, 1);
    game.remove_player(0);
    game.join(0, 0);
    game.tick(0.05, &[here(2, 0.)]);
    assert_eq!(game.players[&0].score, 0);
    assert_eq!(game.players[&2].score, 100);
}

#[test]
fn one_in_the_chamber_gives_ammo_on_melee_and_survival_bonus_on_elimination() {
    let mut game = arena(Mode::OneInTheChamber);
    for life in 1..=3 {
        assert!(game.fire(0));
        assert!(!game.fire(0));
        assert!(game.kill(Some(0), 1, Vec3::ZERO, KillCause::Melee));
        assert_eq!(game.respawn(1), life < 3);
    }
    assert_eq!(game.players[&0].score, 35);
    assert_eq!(game.winner, Some(Winner::Player(0)));
}

#[test]
fn axe_bankrupts_the_target() {
    let mut game = arena(Mode::SticksAndStones);
    frag(&mut game, 1, 0);
    assert_eq!(game.players[&1].score, 10);
    game.respawn(0);
    game.kill(Some(0), 1, Vec3::ZERO, KillCause::Axe);
    assert_eq!(game.players[&1].score, 0);
    assert_eq!(game.players[&0].score, 5);
    game.tick(300., &[]);
    assert_eq!(game.winner, Some(Winner::Player(0)));
}

#[test]
fn sharpshooter_rotates_seven_common_weapons_then_doubles_the_final_score() {
    let mut game = arena(Mode::Sharpshooter);
    let mut seen = std::collections::HashSet::new();
    for round in 0..7 {
        assert_eq!(game.weapon(0), game.weapon(1));
        assert!(game.attachments(0).eq(game.attachments(1)));
        assert!(game.attachments(0).all(|item| item != "dw"));
        assert!(seen.insert(game.weapon(0).unwrap()));
        if round == 6 {
            frag(&mut game, 0, 1);
        }
        game.tick(45., &[]);
    }
    assert_eq!(game.players[&0].score, 20);
    assert_eq!(game.winner, Some(Winner::Player(0)));
}

#[test]
fn streaks_unlock_once_per_cycle_and_survive_death_while_progress_resets() {
    let mut game = arena(Mode::TeamDeathmatch);
    assert!(!game.select_streaks(0, ["spyplane"; 3].map(String::from)));
    game.set_hardline(0, true);
    for _ in 0..4 {
        frag(&mut game, 0, 1);
        game.respawn(1);
    }
    assert_eq!(game.spend_streak(0, 0).as_deref(), Some("spyplane"));
    assert!(game.spend_streak(0, 0).is_none());
    frag(&mut game, 0, 1);
    assert_eq!(game.players[&0].ready, [false, true, true]);
    game.respawn(1);
    frag(&mut game, 1, 0);
    assert_eq!(game.players[&0].streak, 0);
    assert!(game.spend_streak(0, 1).is_none());
    game.respawn(0);
    assert_eq!(game.spend_streak(0, 1).as_deref(), Some("missile_drone"));
}

#[test]
fn profile_rewards_each_finished_match_once_and_prestige_preserves_combat_stats() {
    let mut game = arena(Mode::FreeForAll);
    game.settings.score_limit = 1;
    let mut profile = Profile::default();
    assert!(!profile.apply(&game, 0));
    frag(&mut game, 0, 1);
    assert!(profile.apply(&game, 0));
    let mut saved: Profile =
        serde_json::from_slice(&serde_json::to_vec(&profile).unwrap()).unwrap();
    assert!(!saved.apply(&game, 0));
    let career = saved.career();
    assert_eq!((career.wins, career.matches, career.kills), (1, 1, 1));
    assert_eq!(saved.next_level_xp(), 800);
    saved.xp = 800;
    assert_eq!(saved.level(), 2);
    assert!(!saved.enter_prestige());
    saved.xp = 1_249_100;
    assert_eq!(saved.level(), 55);
    assert!(saved.enter_prestige());
    assert_eq!(
        (saved.level(), saved.prestige, saved.career().kills),
        (1, 1, 1)
    );
}

#[test]
fn combat_records_keep_modes_separate_and_the_longest_streak() {
    let mut profile = Profile::default();
    assert_eq!(profile.rank(), "Private First Class");
    let mut game = arena(Mode::TeamDeathmatch);
    game.settings.score_limit = 2;
    game.kill(Some(0), 1, Vec3::ZERO, KillCause::Headshot);
    game.respawn(1);
    frag(&mut game, 0, 1);
    assert!(profile.apply(&game, 0));
    let mut game = arena(Mode::KillConfirmed);
    game.settings.score_limit = 1;
    frag(&mut game, 0, 1);
    game.tick(0.05, &[here(0, 0.)]);
    assert!(profile.apply(&game, 0));
    let saved: Profile = serde_json::from_slice(&serde_json::to_vec(&profile).unwrap()).unwrap();
    let overall = saved.career();
    assert_eq!(
        (
            overall.matches,
            overall.kills,
            overall.headshots,
            overall.best_streak
        ),
        (2, 3, 1, 2)
    );
    assert_eq!(saved.record(Mode::KillConfirmed).captures, 1);
    assert_eq!(saved.record(Mode::TeamDeathmatch).captures, 0);
    assert_eq!(saved.record(Mode::FreeForAll), Record::default());
    profile.xp = 1_197_300;
    assert_eq!(profile.rank(), "Commander");
}
