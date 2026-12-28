// SPDX-License-Identifier: MPL-2.0

//! The app sends text, Morse code, packets and pictures: into a recording, with a made-up Pluto that hears itself, and
//! with a made-up transceiver.

use std::path::PathBuf;

use gpui::TestAppContext;
use perfect_sdr_engine::pluto::made_up::{MadeUp, Setup};
use serde_json::{Value, json};

use super::on_air::{allow, connected, listen, sending};
use super::{Device, Running, transceiver};
use crate::digital::{MODE, SWITCH};
use crate::outgoing::{TEXT, TO};
use crate::sstv_send::{MODE as PICTURE_MODE, WORDS};
use crate::station::Screen;
use crate::tablet::quick_log::LINE;
use crate::transceiver::send::SOUND;

const DIAL: f64 = 145.1e6;

fn is_over(state: &Value) -> bool {
    state["sending_text"]["running"] == json!(false)
}

/// Sends until one of these was read. A computer with much to do leaves gaps in the made-up signal.
#[track_caller]
fn is_read(app: &mut Running, send: impl Fn(&mut Running), wanted: &[&str]) -> Value {
    let mut last = Value::Null;
    for _ in 0..12 {
        app.call("digital", json!({"clear": true}));
        send(app);
        app.until("it does not end", is_over);
        for _ in 0..20 {
            app.wait(0.05);
            last = app.call("digital", json!({}));
            let all = last["text"].to_string().to_uppercase();
            if wanted.iter().any(|w| all.contains(w)) {
                return last;
            }
        }
    }
    panic!("{wanted:?} is not in {last:#}");
}

fn key(app: &mut Running, text: &str) {
    app.call("input", json!({"action": "key", "text": text}));
}

fn picture(app: &Running) -> PathBuf {
    let path = app.home.join("made up.png");
    let made = image::RgbImage::from_fn(400, 300, |x, y| image::Rgb([x as u8, y as u8, 99]));
    made.save(&path).unwrap();
    path
}

#[gpui::test]
fn text_on_the_air_is_read_again(cx: &mut TestAppContext) {
    let radio = MadeUp::start(Setup::default()).unwrap();
    let mut app = connected(cx, &radio);
    for (side, mode) in [("USB", "PSK125"), ("LSB", "RTTY 75")] {
        listen(&mut app, DIAL, side);
        app.call("digital", json!({"on": true, "mode": mode, "clear": true}));
        if !app.look(|s| s.sends_on_air()) {
            assert!(allow(&mut app));
        }
        app.look(|s| s.texts.insert(LINE, "Q2XYZ 579 Ada".into()));
        let send = |app: &mut Running| {
            // A computer with much to do can lose the radio, and then a person has to allow it again.
            while !app.look(|s| s.sends_on_air()) {
                app.until("the radio does not come back", |s| {
                    sending(s)["has_transmitter"] == json!(true)
                });
                allow(app);
            }
            let text = "{call} de {mycall} ur {rst} dr {name}";
            let state = app.call("digital", json!({"send": text}));
            assert_eq!(state["sending"]["running"], true, "{state}");
            assert_eq!(state["sending"]["on_the_air"], true);
            // More of it goes into the same transmission.
            let state = app.call("digital", json!({"send": "and more text"}));
            let words = state["sending"]["text"].as_str().unwrap().to_uppercase();
            assert!(
                words.contains("Q2XYZ DE Q0AAA UR 579 DR ADA AND"),
                "{words}"
            );
        };
        // Whether every letter is right is tested without the time that this takes, in `outgoing.rs` of the app.
        let wanted = ["Q2XYZ", "Q0AAA", "579", "ADA", "MORE", "TEXT"];
        is_read(&mut app, send, &wanted);
        app.until("the carrier stays", |_| radio.is_silent());
    }
}

#[gpui::test]
fn packets_go_on_the_air(cx: &mut TestAppContext) {
    let radio = MadeUp::start(Setup::default()).unwrap();
    let mut app = connected(cx, &radio);
    listen(&mut app, 144.8e6, "NFM");
    let aprs = "Packet 1200, APRS";
    app.call("digital", json!({"on": true, "mode": aprs}));
    assert!(allow(&mut app));
    // That packets like these can be read is tested where they are made.
    let send = |app: &mut Running, what: Value| {
        radio.take_aired();
        let state = app.call("digital", what)["sending"].clone();
        assert_eq!(state["running"], true, "{state}");
        app.until("it does not end", is_over);
        let aired = radio.take_aired();
        assert!(aired.iter().any(|x| x.norm() > 0.01));
        state["last_packet"].as_str().unwrap().to_string()
    };
    let raw = send(&mut app, json!({"send": "hello there", "to": "q2xyz-7"}));
    assert_eq!(raw, "Q0AAA>APZPSD,WIDE1-1::Q2XYZ-7  :hello there{1");

    // Without a place there is nothing to tell.
    app.look(|s| s.texts.insert("Grid locator", String::new()));
    let place = json!({"position": true, "send": "at home"});
    assert!(app.try_call("digital", place.clone()).is_err());
    app.call("set", json!({"values": {"Grid locator": "JO62"}}));
    let raw = send(&mut app, place);
    assert_eq!(raw, "Q0AAA>APZPSD,WIDE1-1:!5230.00N/01300.00E-at home");

    app.call("digital", json!({"mode": "Packet 9600"}));
    assert!(app.try_call("digital", json!({"send": "x"})).is_err());
}

#[gpui::test]
fn morse_code_waits_in_a_row_and_can_be_stopped(cx: &mut TestAppContext) {
    let radio = MadeUp::start(Setup::default()).unwrap();
    let mut app = connected(cx, &radio);
    listen(&mut app, 145.05e6, "CW");
    app.call("set", json!({"values": {"Morse speed": "25 wpm"}}));
    app.call(
        "macros",
        json!({"action": "save", "place": 2, "title": "Short", "text": "E{mycall}"}),
    );
    assert!(allow(&mut app));
    app.look(|s| s.outgoing.is_open = true);
    app.wait(0.1);
    // A key sends a macro, also while one types.
    app.look(|s| s.edit(TEXT));
    key(&mut app, "f2");
    app.until("it does not begin", |s| {
        s["sending_text"]["text"] == "EQ0AAA" && s["sending_text"]["running"] == true
    });
    app.look(|s| s.texts.insert(TEXT, "TT".into()));
    key(&mut app, "enter");
    assert_eq!(app.look(|s| s.text(TEXT).to_string()), "");
    assert_eq!(app.look(|s| s.editing), Some(TEXT));
    app.until("the second does not follow", |s| {
        let text = s["sending_text"]["text"].as_str().unwrap_or("");
        text.ends_with("TT")
    });
    app.until("it does not end", is_over);

    app.call(
        "digital",
        json!({"send": "a text that is long enough to be stopped"}),
    );
    app.call("digital", json!({"send": "never"}));
    app.wait(0.3);
    key(&mut app, "escape");
    app.until("it does not stop", |s| is_over(s) && radio.is_silent());
    app.wait(0.5);
    let state = app.call("state", json!({}));
    assert!(is_over(&state) && state["sending_text"]["letters_left"] == 0);

    // Fields that cannot be filled in are said.
    app.look(|s| s.texts.insert(LINE, String::new()));
    let error = app
        .try_call("digital", json!({"send": "{call} k"}))
        .unwrap_err();
    assert!(error.contains("callsign of the other station"), "{error}");
    assert!(app.try_call("digital", json!({"ready": 99})).is_err());
}

#[gpui::test]
fn without_permission_it_is_a_recording(cx: &mut TestAppContext) {
    let radio = MadeUp::start(Setup::default()).unwrap();
    let mut app = connected(cx, &radio);
    listen(&mut app, DIAL, "NFM");
    app.call("digital", json!({"on": true, "mode": "PSK125"}));
    let send = json!({"send": "test de {mycall}"});
    let error = app.try_call("digital", send.clone()).unwrap_err();
    assert!(error.contains("USB or LSB"), "{error}");
    listen(&mut app, DIAL, "USB");
    // Too far away from the dial for a transmitter.
    let far = json!({"send": "x", "signal_hz": DIAL + 100.0});
    assert!(app.try_call("digital", far).is_err());
    app.call("digital", json!({"signal_hz": DIAL + 1_000.0}));
    let state = app.call("digital", send);
    assert_eq!(state["sending"]["on_the_air"], false);
    app.until("it does not end", is_over);
    assert!(radio.take_aired().is_empty() && radio.is_silent());
    let (_, seconds, place) = app.look(|s| s.last_test()).unwrap();
    assert!((1.0..10.0).contains(&seconds), "{seconds}");
    assert_eq!((place.hz, place.mode.label()), (DIAL, "USB"));
}

#[gpui::test]
fn a_picture_is_sent(cx: &mut TestAppContext) {
    let radio = MadeUp::start(Setup::default()).unwrap();
    let mut app = connected(cx, &radio);
    let path = picture(&app);
    listen(&mut app, 145.5e6, "NFM");
    app.call("show", json!({"screen": "SSTV"}));
    let file = path.to_str().unwrap();
    app.call("set", json!({"values": {PICTURE_MODE: "PD240"}}));
    let error = app.try_call("sstv", json!({"send": file})).unwrap_err();
    assert!(error.contains("Longest transmission"), "{error}");
    assert!(
        app.try_call("sstv", json!({"send": "not there.png"}))
            .is_err()
    );

    app.call(
        "set",
        json!({"values": {PICTURE_MODE: "Robot 36", WORDS: "CQ {mycall}"}}),
    );
    assert!(allow(&mut app));
    app.wait(0.2);
    app.look(|s| s.press_send_picture());
    app.until("it does not begin", |s| {
        s["sending_picture"]["running"] == true && !radio.is_silent()
    });
    app.until("it is not received", |s| {
        s["sstv"]["mode"] == "Robot 36" && s["sstv"]["rows"].as_u64() > Some(8)
    });
    // The large place stays with what is received, and the part that sends cannot be folded away.
    assert!(app.look(|s| s.shown_picture().title).contains("Robot 36"));
    app.look(|s| s.press_send_part());
    assert!(app.look(|s| s.is_send_open()));
    app.look(|s| s.press_send_picture());
    app.until("it does not end", |s| {
        s["sending_picture"]["running"] == false && radio.is_silent()
    });
    app.look(|s| s.drop_picture_to_send());
    app.wait(0.2);
    assert!(!app.look(|s| s.is_send_open()));
    app.look(|s| s.press_send_part());
    assert!(app.look(|s| s.is_send_open()));
}

#[gpui::test]
fn a_transceiver_sends_text_and_morse_code(cx: &mut TestAppContext) {
    let (mut app, told) = transceiver::connected(cx);
    let address = super::digital::radio(Vec::new());
    app.call("radio", json!({"action": "connect", "radio": address}));
    app.call("set", json!({"values": {"Callsign": "Q0AAA"}}));
    listen(&mut app, 28.12e6, "USB");
    app.call("digital", json!({"on": true, "mode": "PSK125"}));
    app.look(|s| s.texts.insert(SOUND, "test:radio".into()));
    transceiver::allow(&mut app);
    let state = app.call("digital", json!({"send": "test de {mycall}"}));
    assert_eq!(state["sending"]["on_the_air"], true, "{state}");
    transceiver::until(&mut app, "on air", |s| s["transmitting"] == true);
    app.until("it does not end", is_over);
    transceiver::until(&mut app, "let go", |s| s["transmitting"] == false);
    for command in ["FA00028120000", "MD2", "TX1", "RX"] {
        assert!(transceiver::has(&told, command), "{command}");
    }

    listen(&mut app, 28.05e6, "CW");
    app.call("digital", json!({"send": "VVV de {mycall}"}));
    transceiver::until(&mut app, "no Morse code", |_| {
        let told = told.lock().unwrap();
        told.iter().any(|t| t.starts_with("KY VVV"))
    });
    assert!(transceiver::has(&told, "MD3"));
    app.until("it does not end", is_over);

    // Outside of the ham bands nothing is sent.
    listen(&mut app, 27.2e6, "USB");
    let error = app.try_call("digital", json!({"send": "x"})).unwrap_err();
    assert!(error.contains("ham bands"), "{error}");
}

#[gpui::test]
fn everything_for_sending_can_be_pressed(cx: &mut TestAppContext) {
    for device in [Device::Computer, Device::Ipad, Device::Iphone] {
        let mut app = Running::start(cx, device);
        let address = super::digital::radio(Vec::new());
        app.call("radio", json!({"action": "connect", "radio": address}));
        app.call(
            "set",
            json!({"values": {"Callsign": "Q0AAA", "Grid locator": "JO62"}}),
        );
        let path = picture(&app);
        for (hz, mode, digital) in [
            (145.0e6, "CW", "PSK31"),
            (145.0e6, "USB", "PSK31"),
            (144.8e6, "NFM", "Packet 1200, APRS"),
        ] {
            listen(&mut app, hz, mode);
            app.call("set", json!({"values": {SWITCH: true, MODE: digital}}));
            app.look(|s| s.outgoing.is_open = true);
            app.look(|s| s.texts.insert(TO, "Q1ABC".into()));
            app.wait(0.1);
            app.press(43, |s| {
                s.show(Screen::Receive);
                s.outgoing.is_open = true;
                s.stop_outgoing();
                s.dialog = None;
                s.popup = None;
            });
        }
        app.call("show", json!({"screen": "SSTV"}));
        app.look(|s| s.picture_to_send(&path)).unwrap();
        app.wait(0.2);
        app.press(43, |s| {
            s.show(Screen::Sstv);
            s.stop_outgoing();
            s.dialog = None;
            s.popup = None;
        });
    }
}
