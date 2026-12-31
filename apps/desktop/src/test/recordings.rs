// SPDX-License-Identifier: MPL-2.0

//! Recordings in the whole app: the recorder, what stands in the files, and everything that is done with them. What the
//! files are like inside is tested in `crates/engine`.

use std::path::PathBuf;

use gpui::TestAppContext;
use serde_json::{Value, json};

use super::radio::{connected, files};
use super::{Device, Running};
use crate::recorder;
use crate::tapes::{self, Way};

const FIRST: &str = "20261224_040506Z_145800000Hz_NFM.wav";
const SECOND: &str = "20261225_180000Z_7074000Hz_USB.wav";

/// A tone in one channel.
fn wav(seconds: u32) -> Vec<u8> {
    let values = (0..seconds * 48_000).map(|i| (9000.0 * (i as f32 / 8.0).sin()) as i16);
    let sound: Vec<u8> = values.flat_map(i16::to_le_bytes).collect();
    let length = sound.len() as u32;
    let mut file = b"RIFF".to_vec();
    file.extend((36 + length).to_le_bytes());
    file.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    file.extend(48_000u32.to_le_bytes());
    file.extend(96_000u32.to_le_bytes());
    file.extend(b"\x02\0\x10\0data");
    file.extend(length.to_le_bytes());
    file.extend(sound);
    file
}

/// Two recordings, of three and of six seconds.
fn filled(cx: &mut TestAppContext, device: Device) -> (Running, PathBuf) {
    let mut app = Running::start(cx, device);
    let folder = app.look(|s| s.recordings_folder());
    std::fs::create_dir_all(&folder).unwrap();
    for (name, seconds) in [(FIRST, 3), (SECOND, 6)] {
        std::fs::write(folder.join(name), wav(seconds)).unwrap();
    }
    app.look(|s| s.show_recordings());
    app.wait(0.2);
    (app, folder)
}

fn names(state: &Value) -> Vec<String> {
    let all = state["files"].as_array().unwrap().iter();
    all.map(|f| f["file"].as_str().unwrap().into()).collect()
}

/// The files are copied and moved in a thread of their own.
fn until(app: &mut Running, what: &str, done: impl Fn() -> bool) {
    for _ in 0..500 {
        if done() {
            return app.wait(0.2);
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
        app.wait(0.05);
    }
    panic!("{what}");
}

#[gpui::test]
fn the_recorder_makes_pauses_and_gives_up(cx: &mut TestAppContext) {
    let mut app = connected(cx);
    assert!(
        app.try_call("recordings", json!({"action": "restart_recording"}))
            .is_err()
    );
    assert!(
        app.try_call("recordings", json!({"action": "pause_recording"}))
            .is_err()
    );
    app.call(
        "set",
        json!({"values": {
            recorder::FORMAT: "MP3", recorder::BITS: "48 kbit/s", recorder::WIDTH: "7 kHz",
            recorder::REMARK: "On the balcony", "Callsign": "Q1ABC", "Record audio": true,
        }}),
    );
    let long = |s: &Value| {
        let all = s["recordings"].as_array().unwrap();
        all.iter().any(|r| r["seconds"].as_f64().unwrap() >= 1.0)
    };
    app.until("nothing is recorded", long);
    let folder = app.look(|s| s.recordings_folder());

    // The pause leaves out what comes.
    let state = app.call("recordings", json!({"action": "pause_recording"}));
    assert_eq!(state["recording"]["paused"], true);
    let state = app.call("recordings", json!({"action": "go_on_recording"}));
    assert_eq!(state["recording"]["paused"], false);

    // Another file begins.
    std::thread::sleep(std::time::Duration::from_millis(1100));
    app.call("recordings", json!({"action": "restart_recording"}));
    let two = |_: &Value| files(&folder).len() == 2;
    app.until("there is no second file", two);
    app.until("the second one is empty", long);

    // Only what was recorded since then is deleted.
    app.call("recordings", json!({"action": "reset_recording"}));
    app.until("it is still there", |_| files(&folder).len() == 1);
    let state = app.call("recordings", json!({}));
    assert_eq!(state["recording"]["sound"], false);
    let file = &state["files"][0];
    assert!(file["file"].as_str().unwrap().ends_with(".mp3"), "{file}");
    assert_eq!(file["note"], "On the balcony");
    assert_eq!(file["callsign"], "Q1ABC");
    assert_eq!(file["mode"], "NFM");
    assert!(file["frequency_hz"].as_f64().unwrap() > 1e6, "{file}");
    assert!(file["start"].is_string(), "{file}");
}

#[gpui::test]
fn recordings_are_found_described_and_put_in_order(cx: &mut TestAppContext) {
    let (mut app, folder) = filled(cx, Device::Computer);
    let all = app.call("recordings", json!({}));
    assert_eq!(names(&all).len(), 2, "{all}");
    app.call("set", json!({"values": {tapes::SORT: "Longest first"}}));
    assert_eq!(names(&app.call("recordings", json!({}))), [SECOND, FIRST]);
    app.call("set", json!({"values": {tapes::SORT: "Oldest first"}}));
    assert_eq!(names(&app.call("recordings", json!({}))), [FIRST, SECOND]);

    app.call(
        "recordings",
        json!({"action": "describe", "file": SECOND, "title": "First contact", "callsign": "Q2XYZ"}),
    );
    let found = app.call("recordings", json!({"find": "q2xyz contact"}));
    assert_eq!(names(&found), [SECOND]);
    assert_eq!(found["files"][0]["title"], "First contact");

    let state = app.call(
        "recordings",
        json!({"action": "rename", "file": SECOND, "name": "Evening"}),
    );
    assert!(names(&state).contains(&"Evening.wav".into()), "{state}");
    // It keeps what it says about itself.
    let found = app.call("recordings", json!({"find": "evening"}));
    assert_eq!(found["files"][0]["frequency_hz"], 7_074_000.0);

    app.call(
        "recordings",
        json!({"action": "make_folder", "name": "Contests"}),
    );
    app.call(
        "recordings",
        json!({"action": "copy", "files": [FIRST, "Evening.wav"], "folder": "Contests"}),
    );
    let there = folder.join("Contests");
    until(&mut app, "nothing is copied", || {
        there.join("Evening.wav").exists() && !app_works(&there)
    });
    app.call(
        "recordings",
        json!({"action": "move", "file": "Evening.wav", "folder": "Contests"}),
    );
    // One of the same name stays.
    until(&mut app, "nothing is moved", || {
        !folder.join("Evening.wav").exists() && files(&there).len() == 3
    });
    let state = app.call("recordings", json!({"folder": "Contests"}));
    assert_eq!(names(&state).len(), 3, "{state}");
    app.call("recordings", json!({"folder": ""}));
    app.call("recordings", json!({"action": "delete", "file": FIRST}));
    assert!(!folder.join(FIRST).exists());

    // Nothing outside of the folder is touched.
    let secret = app.home.join("secret.wav");
    std::fs::write(&secret, "x").unwrap();
    for wrong in [
        json!({"action": "delete", "file": secret}),
        json!({"action": "delete", "file": "../../secret.wav"}),
        json!({"action": "rename", "file": "Contests/../../secret.wav", "name": "a"}),
        json!({"action": "delete"}),
        json!({"action": "make_folder", "name": ".."}),
        json!({"action": "describe", "file": "none.wav", "title": "x"}),
        json!({"folder": "nowhere"}),
        json!({"action": "sing"}),
    ] {
        assert!(
            app.try_call("recordings", wrong.clone()).is_err(),
            "{wrong}"
        );
    }
    assert!(secret.exists());
}

/// Whether half a file is there.
fn app_works(folder: &std::path::Path) -> bool {
    let all = files(folder);
    all.iter()
        .any(|f| f.extension().is_some_and(|e| e == "part"))
}

#[gpui::test]
fn a_part_is_played_again_and_slower(cx: &mut TestAppContext) {
    let (mut app, _) = filled(cx, Device::Computer);
    let state = app.call(
        "recordings",
        json!({"file": SECOND, "loop_from": 1.0, "loop_to": 2.0, "speed": 0.5}),
    );
    assert!(!state["playing"].is_null(), "{state}");
    let part = |app: &mut Running| app.look(|s| s.tape().unwrap().looped());
    let (a, b) = part(&mut app).unwrap();
    assert!((a - 1.0).abs() < 0.01 && (b - 2.0).abs() < 0.01);
    for wrong in [
        json!({"speed": 5}),
        json!({"loop_from": 3.0, "loop_to": 3.0}),
        json!({"loop_from": -1.0}),
    ] {
        assert!(
            app.try_call("recordings", wrong.clone()).is_err(),
            "{wrong}"
        );
    }
    app.call("recordings", json!({"action": "no_loop"}));
    assert_eq!(part(&mut app), None);

    // The same with the buttons.
    app.call("recordings", json!({"action": "pause", "seconds": 4.0}));
    app.wait(0.1);
    app.look(|s| s.loop_to_here());
    let (a, b) = part(&mut app).unwrap();
    assert!(a < 0.01 && (b - 4.0).abs() < 0.3, "{a} {b}");
    app.look(|s| s.no_loop());

    // What is typed goes into the file.
    app.look(|s| {
        s.texts.insert(tapes::TITLE, "Beacon".into());
        s.texts.insert(tapes::NAME, "beacon".into());
        s.save_tape().unwrap();
    });
    let state = app.call("recordings", json!({"find": "beacon"}));
    assert_eq!(names(&state), ["beacon.wav"]);
    assert_eq!(state["files"][0]["title"], "Beacon");
    app.call("recordings", json!({"action": "close"}));
    assert_eq!(app.look(|s| s.text(tapes::TITLE).to_string()), "");
}

#[gpui::test]
fn several_are_marked_and_moved(cx: &mut TestAppContext) {
    let (mut app, folder) = filled(cx, Device::Computer);
    let away = app.home.join("Archive");
    app.look(|s| {
        s.toggle_marking();
        s.touch_tape(&folder.join(FIRST));
        s.touch_tape(&folder.join(SECOND));
        s.touch_tape(&folder.join(SECOND));
        s.use_tape_folder(Way::Move, &away);
    });
    until(&mut app, "it is not moved", || away.join(FIRST).exists());
    assert_eq!(files(&folder), [folder.join(SECOND)]);
    app.look(|s| {
        s.toggle_marking();
        s.mark_all();
        s.ask_delete_marked();
    });
    assert!(folder.join(SECOND).exists());
    let station = app.station.clone();
    station.update(&mut app.cx, |s, cx| s.answer_yes(cx));
    app.wait(0.1);
    assert!(!folder.join(SECOND).exists());
}

#[gpui::test]
fn the_recorder_stays_available_when_a_file_opens_and_closes(cx: &mut TestAppContext) {
    for device in [Device::Computer, Device::Ipad] {
        let (mut app, folder) = filled(cx, device);
        app.listen();
        for playing in [false, true, false] {
            if playing {
                app.look(|s| s.open_recording(&folder.join(FIRST)).unwrap());
            } else {
                app.look(|s| s.close_recording());
            }
            app.wait(0.2);
            let nodes = app.heard();
            let file = if playing {
                "Other file"
            } else {
                "Choose a file"
            };
            for action in ["Record", "Stop", file, "Plan a recording"] {
                let count = nodes
                    .iter()
                    .filter(|n| n.role == "Button" && n.name == action)
                    .count();
                assert_eq!(count, 1, "{device:?}: {action}, playing={playing}");
            }
        }
        app.tab_to("Plan a recording");
        app.tap("enter");
        assert!(app.look(|s| s.opened() == Some(crate::station::Dialog::Schedule)));
    }
}

#[gpui::test]
fn everything_on_the_page_can_be_pressed(cx: &mut TestAppContext) {
    for device in [Device::Computer, Device::Ipad, Device::Iphone] {
        let (mut app, folder) = filled(cx, device);
        for (details, marking) in [(true, false), (false, true)] {
            app.press(34, |s| {
                s.dialog = None;
                if s.player.path.is_none() && folder.join(SECOND).exists() {
                    s.try_recording(&folder.join(SECOND));
                }
                s.tapes.details = details;
                s.tapes.marking = marking;
                s.tapes.sorting = marking;
                s.show_recordings();
            });
        }
    }
}
