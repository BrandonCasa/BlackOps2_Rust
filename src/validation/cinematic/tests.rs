use super::*;
use serde_json::json;

fn start() -> (tempfile::TempDir, Playback) {
    let dir = tempfile::tempdir().unwrap();
    let controller = Controller::new(7, dir.path().to_owned(), 1, 1);
    let mut movie = Playback::new(r"C:\Maps\cinéma.bik".into(), &controller);
    // Split at every byte, including within the UTF-8 path.
    for byte in
        "{\"event\":\"property-change\",\"name\":\"path\",\"data\":\"c:/maps/cinéma.bik\"}\r\n"
            .bytes()
    {
        movie.receive(&[byte], &mut vec![]).unwrap();
    }
    assert!(movie.observed_file);
    movie.released = true;
    for (name, value) in [("duration", 90.), ("speed", 1.), ("time-pos", 89.7)] {
        movie.observe(json!({"event":"property-change","name":name,"data":value}));
    }
    (dir, movie)
}

fn captured() -> (tempfile::TempDir, Playback) {
    let (dir, mut movie) = start();
    for index in 0..3 {
        std::fs::write(movie.capture_path(index), b"capture").unwrap();
        movie.pending_captures[index] = true;
        movie.observe(json!({"request_id":100 + index,"error":"success"}));
    }
    (dir, movie)
}

#[test]
fn natural_eof_and_successful_exit_are_both_required_for_the_report() {
    for success in [false, true] {
        let (dir, mut movie) = captured();
        assert!(movie.exited(true).is_err());
        movie.observe(json!({"event":"end-file","reason":"eof"}));
        movie.observe(json!({"event":"property-change", "name":"duration", "data":null}));
        assert_eq!(movie.report.duration, Some(90.));
        assert!(!movie.report.complete);
        if !success {
            let reason = movie.exited(false).unwrap_err();
            assert!(movie.failed(reason));
            assert!(!movie.failed("later failure".into()));
        } else {
            movie.exited(true).unwrap();
        }
        let saved = crate::persistence::read::<Value>(&dir.path().join("ending.json"))
            .unwrap()
            .unwrap();
        assert_eq!(saved["complete"], success);
        assert_eq!(saved["failure"].is_null(), success);
        assert_eq!(saved["terminal"]["reason"], "eof");
        assert_eq!(saved["captures"].as_array().unwrap().len(), 3);
    }
}

#[test]
fn missing_or_unrequested_captures_and_interrupted_playback_do_not_count() {
    for message in [
        json!({"event":"seek"}),
        json!({"event":"property-change","name":"time-pos","data":9}),
        json!({"event":"property-change","name":"speed","data":2}),
        json!({"event":"property-change","name":"path","data":"intro.bik"}),
    ] {
        let (_dir, mut movie) = captured();
        movie.observe(message);
        let reason = movie.report.failure.clone().unwrap();
        movie.observe(json!({"event":"end-file","reason":"eof"}));
        assert_eq!(movie.exited(true).unwrap_err(), reason);
    }
    for stale in [false, true] {
        let (_dir, mut movie) = start();
        if stale {
            std::fs::write(movie.capture_path(0), b"old").unwrap();
        } else {
            movie.pending_captures[0] = true;
        }
        movie.observe(json!({"request_id":100,"error":"success"}));
        assert!(movie.report.failure.is_some());
        assert!(movie.report.captures[0].is_none());
    }
}

#[test]
fn control_batches_preserve_order_and_pausing_only_suspends_the_progress_clock() {
    let (_dir, mut movie) = start();
    let mut controls = Vec::new();
    movie
        .receive(
            br#"{"event":"client-message","args":["validator-toggle-pause"]}
{"event":"client-message","args":["validator-abort"]}
{"event":"client-message","args":["validator-sk"#,
            &mut controls,
        )
        .unwrap();
    assert_eq!(controls, [Control::TogglePause, Control::Abort]);
    assert!(movie.receive(b"ip\"]}\n", &mut controls).is_err());
    let stale = Instant::now() - Duration::from_secs(10);
    movie.last_advance = stale;
    assert!(movie.check_telemetry().is_err());
    movie.pause(true);
    movie.last_advance = stale;
    assert!(movie.check_telemetry().is_ok());
    movie.last_message = stale;
    assert!(movie.check_telemetry().is_err());
}
