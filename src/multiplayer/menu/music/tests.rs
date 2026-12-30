use super::*;
use crate::multiplayer::rules::Mode;

#[test]
fn match_cues_use_score_time_overtime_and_the_local_result_in_priority_order() {
    let mut rules = MatchRules::new(Mode::TeamDeathmatch, &[]);
    rules.settings.score_limit = 100;
    rules.settings.time_limit = 600;
    rules.remaining = 90.;
    rules.scores[1] = 89;
    assert_eq!(match_cue(&rules, 3, 0), Cue::Play);
    rules.scores[1] = 90;
    assert_eq!(match_cue(&rules, 3, 0), Cue::Pressure);
    rules.remaining = 30.;
    assert_eq!(match_cue(&rules, 3, 0), Cue::Countdown);
    rules.overtime = true;
    assert_eq!(match_cue(&rules, 3, 0), Cue::Overtime);
    rules.phase = Phase::Intermission;
    assert_eq!(match_cue(&rules, 3, 0), Cue::Halftime);
    rules.phase = Phase::Finished;
    assert_eq!(match_cue(&rules, 3, 0), Cue::Draw);
    rules.winner = Some(Winner::Team(0));
    assert_eq!(match_cue(&rules, 3, 0), Cue::Victory);
    assert_eq!(match_cue(&rules, 5, 1), Cue::Loss);
}

#[test]
fn free_for_all_uses_kills_and_handles_no_time_or_score_limit() {
    let mut rules = MatchRules::new(Mode::FreeForAll, &[]);
    assert!(rules.join(4, 0));
    let player = rules.players.get_mut(&4).unwrap();
    player.score = 800;
    player.kills = 8;
    rules.settings.score_limit = 10;
    rules.settings.time_limit = 0;
    rules.remaining = 0.;
    assert_eq!(match_cue(&rules, 4, 0), Cue::Play);
    rules.players.get_mut(&4).unwrap().kills = 9;
    assert_eq!(match_cue(&rules, 4, 0), Cue::Pressure);
    rules.settings.score_limit = 0;
    assert_eq!(match_cue(&rules, 4, 0), Cue::Play);
    rules.phase = Phase::Finished;
    rules.winner = Some(Winner::Player(4));
    assert_eq!(match_cue(&rules, 4, 0), Cue::Victory);
    assert_eq!(match_cue(&rules, 8, 0), Cue::Loss);
}

fn track(alias: &str) -> Track {
    Track {
        alias: alias.to_owned(),
        source: Handle::default(),
        entity: None,
        queued_at: 0.,
        level: 0.,
        gain: 0.,
        started: false,
    }
}

#[test]
fn missing_cues_use_related_fallbacks_without_restarting_the_bed_or_repeating_spawn() {
    let mut world = World::new();
    let mut music = Music::default();
    for alias in ["mus_load", "mus_spawn_st6", "mus_underscore", "mus_victory"] {
        music.files.insert(alias.into(), format!("{alias}.wav"));
    }
    let mut request = |music: &mut Music, cue, round| {
        music.request(
            Scene {
                game: 1,
                round,
                cue,
            },
            "mp_hijacked",
            "seal6_snw",
            &mut world.commands(),
        );
    };
    request(&mut music, Cue::Loading, 0);
    assert_eq!(music.requested.as_deref(), Some("mus_load_mp_hijacked"));
    assert_eq!(music.candidates.pop_front().as_deref(), Some("mus_load"));
    request(&mut music, Cue::Play, 1);
    assert_eq!(
        music.candidates.pop_front().as_deref(),
        Some("mus_spawn_st6")
    );
    assert_eq!(
        music.candidates.pop_front().as_deref(),
        Some("mus_underscore")
    );
    music.active = Some(track("mus_underscore"));
    request(&mut music, Cue::Pressure, 1);
    request(&mut music, Cue::Play, 1);
    assert_eq!(music.active.as_ref().unwrap().alias, "mus_underscore");
    assert!(music.candidates.is_empty());
    request(&mut music, Cue::Play, 2);
    assert_eq!(music.requested.as_deref(), Some("mus_spawn_short_st6"));
    assert_eq!(
        music.candidates.pop_front().as_deref(),
        Some("mus_spawn_st6")
    );
    request(&mut music, Cue::Victory, 2);
    assert_eq!(music.candidates.pop_front().as_deref(), Some("mus_victory"));
    request(&mut music, Cue::Victory, 2);
    assert!(music.candidates.is_empty());
    request(&mut music, Cue::Draw, 2);
    assert!(music.candidates.is_empty());
    assert!(!music.fade_for_exit());
}

#[test]
fn detached_music_sink_applies_master_and_music_once_then_fades_out_for_handoff() {
    let (player, _queue) = rodio::Player::new();
    let mut sink = AudioSink::new(player);
    let mut active = track("mus_menu");
    active.adjust(&mut sink, 0.5 * 0.25, 0.5);
    assert_eq!(sink.volume().to_linear(), 0.0625);
    active.adjust(&mut sink, 0., 0.5);
    assert_eq!(sink.volume().to_linear(), 0.);
    active.adjust(&mut sink, 0.5 * 0.25, 0.);
    assert_eq!(sink.volume().to_linear(), 0.125);
    let mut music = Music {
        active: Some(active),
        ..default()
    };
    assert!(music.fade_for_exit());
    music.request(
        Scene {
            game: 0,
            round: 0,
            cue: Cue::Exit,
        },
        "",
        "",
        &mut World::new().commands(),
    );
    assert!(music.active.is_none());
    music
        .outgoing
        .as_mut()
        .unwrap()
        .adjust(&mut sink, 0.125, -1.);
    assert_eq!(sink.volume().to_linear(), 0.);
    assert!(!music.fade_for_exit());
}

#[test]
fn unsupported_local_sources_cannot_reach_the_playback_decoder() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    fs::write(root.join("mus_menu.wav"), []).unwrap();
    fs::write(root.join("mus_load.mp3"), []).unwrap();
    fs::write(root.join("other.flac"), []).unwrap();
    fs::write(root.join("mus_unplayable.sabs"), []).unwrap();
    fs::write(
        root.join("cues.json"),
        br#"{
        "mus_menu":"other.flac", "mus_victory":"missing.ogg",
        "mus_underscore":"../outside.mp3", "mus_loss":"https://example.org/music.ogg"
    }"#,
    )
    .unwrap();
    let files = library(&root);
    assert_eq!(files.len(), 2);
    assert_eq!(files["mus_menu"], "other.flac");
    assert_eq!(files["mus_load"], "mus_load.mp3");
    for file in [
        "../other.wav",
        "/outside.wav",
        "http://example.org/other.ogg",
        "C:/test.mp3",
        "assets.sabs",
        "bad#clip.flac",
        "foo\\bar.wav",
    ] {
        assert!(!local_file(&root, file));
    }
    assert!(!decodable(&AudioSource {
        bytes: vec![1, 2, 3].into()
    }));
}
