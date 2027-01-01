// SPDX-License-Identifier: MPL-2.0

//! The app with nothing but a transceiver, whose sound arrives at a made-up sound card.

use std::f64::consts::TAU;
use std::time::{Duration, Instant};

use gpui::TestAppContext;
use perfect_sdr_dsp::digital::Sender;
use perfect_sdr_engine::{DigitalMode, plug_in, unplug};
use serde_json::{Value, json};

use super::transceiver::{allow, connected, has};
use super::{Device, Running};
use crate::sound_card::{CHANNEL, DIAL, DIAL_MODE, INPUT, LABEL, LEVEL, SIDEBAND, USE};
use crate::station::{Mode, Station};
use crate::transceiver::SWITCH;

/// A tone on the left side, and a louder one on the right.
fn tones(left: f64, right: f64) -> Vec<[f32; 2]> {
    let at = |i: usize, level: f64| (level * (TAU * i as f64 / 48.0).sin()) as f32;
    (0..48_000).map(|i| [at(i, left), at(i, right)]).collect()
}

fn state(app: &mut Running) -> Value {
    app.call("transceiver", json!({}))["sound_card"].take()
}

/// Waits until the tool says this about the sound card.
#[track_caller]
fn until(app: &mut Running, what: &str, done: impl Fn(&Value) -> bool) -> Value {
    app.until(what, |s| done(&s["transceiver"]["sound_card"]))["transceiver"]["sound_card"].take()
}

fn choose(app: &mut Running, id: &str) {
    app.look(|s| {
        s.choose_device(INPUT, id.into());
        s.press_sound_card();
    });
    until(app, "sound", |s| !s["input_percent"].is_null());
}

/// Frequency and mode of the selected receiver.
fn place(app: &mut Running) -> (f64, Mode) {
    app.look(|s| s.receiver().map(|r| (r.frequency, r.mode)).unwrap())
}

fn notice(app: &mut Running) -> String {
    app.look(|s| s.notice.clone().map(|n| n.0).unwrap_or_default())
}

#[gpui::test]
fn a_transceiver_is_the_only_radio(cx: &mut TestAppContext) {
    let id = "test:alone";
    plug_in(id, "Made-up sound card", tones(0.2, 0.6));
    let mut app = Running::start_new(cx, Device::Computer);
    assert_eq!(state(&mut app)["used"], false);
    // A program could listen to the room with it.
    let denied = [
        ("set", json!({"values": {INPUT: "Made-up sound card"}})),
        (
            "radio",
            json!({"action": "connect", "radio": format!("sound:{id}")}),
        ),
    ];
    for (tool, arguments) in denied {
        let why = app.try_call(tool, arguments).unwrap_err();
        assert!(why.contains("Only a person"), "{why}");
    }
    choose(&mut app, id);
    app.look(|s| {
        let radio = s.current().unwrap();
        assert_eq!(radio.name(), LABEL);
        // It is heard from the transceiver.
        assert!(s.receivers.iter().all(|r| r.muted && !r.waiting));
        assert!(s.hears_transceiver());
        assert!(!s.offers_sound_card());
    });
    let level = |s: &Value| s["input_percent"].as_f64().unwrap_or(0.0);
    until(&mut app, "both sides", |s| (level(s) - 40.0).abs() < 4.0);
    app.call("set", json!({"values": {CHANNEL: "Right"}}));
    until(&mut app, "the right side", |s| {
        (level(s) - 60.0).abs() < 4.0
    });
    assert_eq!(state(&mut app)["too_loud"], false);
    app.call("set", json!({"values": {LEVEL: 80}}));
    until(&mut app, "too loud", |s| s["too_loud"] == true);
    assert!(app.look(|s| s.input_level().unwrap().1));
    app.call("set", json!({"values": {LEVEL: 50, CHANNEL: "Left"}}));
    until(&mut app, "good again", |s| {
        s["too_loud"] == false && level(s) < 25.0
    });

    // Without a connection a person says where the dial is.
    app.call("set", json!({"values": {DIAL: "7.074"}}));
    until(&mut app, "the typed dial", |s| s["dial_hz"] == 7.074e6);
    assert_eq!(place(&mut app), (7.074e6, Mode::Usb));
    app.until("the band", |_| true);
    app.call("receiver", json!({"frequency_hz": 7.0755e6}));
    app.wait(0.2);
    // That is in the sound, so nobody has to do anything.
    assert_eq!(state(&mut app)["dial_hz"], 7.074e6);
    assert_eq!(place(&mut app).0, 7.0755e6);
    app.call("receiver", json!({"frequency_hz": 14.1e6}));
    app.wait(0.2);
    assert_eq!(
        notice(&mut app),
        "Set your transceiver to 14.1000 MHz and USB, the app cannot tune it"
    );
    assert_eq!(state(&mut app)["dial_hz"], 14.1e6);
    assert_eq!(app.look(|s| s.text(DIAL).to_string()), "14.1");
    app.look(|s| s.set_mode(Mode::Lsb));
    app.wait(0.2);
    assert_eq!(app.look(|s| s.option(DIAL_MODE)), "LSB");
    let is_below = |s: &mut Station| s.current().unwrap().center < 14.1e6;
    app.until("the other sideband", |_| true);
    app.wait(1.0);
    assert!(app.look(is_below));

    // Pulled out and plugged in again.
    unplug(id);
    until(&mut app, "gone", |s| {
        s["status"].as_str().unwrap().contains("sound card")
    });
    plug_in(id, "Made-up sound card", tones(0.2, 0.2));
    until(&mut app, "back", |s| level(s) > 10.0);
    assert_eq!(place(&mut app), (14.1e6, Mode::Lsb));

    // It is there after the next start, and still silent.
    app.wait(3.0);
    let mut app = app.start_again(cx);
    until(&mut app, "after the start", |s| level(s) > 10.0);
    assert!(app.look(|s| s.receivers.iter().all(|r| r.muted)));
    assert_eq!(state(&mut app)["dial_hz"], 14.1e6);
    app.call("transceiver", json!({"action": "leave_sound_card"}));
    app.wait(0.2);
    assert!(app.look(|s| s.radios.is_empty() && s.offers_sound_card()));
    assert_eq!(state(&mut app)["used"], false);
    // The person has chosen it before.
    app.call("transceiver", json!({"action": "use_sound_card"}));
    until(&mut app, "used by a program", |s| level(s) > 10.0);
    unplug(id);
}

#[gpui::test]
fn the_app_and_the_dial_stay_together(cx: &mut TestAppContext) {
    let id = "test:dial";
    let mut sender = Sender::new(DigitalMode::from_label("PSK31").unwrap(), 1_300.0, false);
    assert!(sender.push("CQ DE Q1ABC Q1ABC PSE K "));
    sender.finish();
    let sound = sender.take(usize::MAX);
    plug_in(id, "Radio", sound.iter().map(|x| [x * 0.5; 2]).collect());
    let (mut app, told) = connected(cx);
    choose(&mut app, id);
    until(&mut app, "the dial", |s| s["dial_hz"] == 7.1e6);
    let (hz, mode) = place(&mut app);
    assert_eq!((hz, mode), (7.1e6, Mode::Lsb));

    // Turned by hand, the receiver goes along with the same tones.
    app.call("receiver", json!({"frequency_hz": 7.099e6}));
    app.wait(0.5);
    assert_eq!(place(&mut app).0, 7.099e6);
    assert!(!told.lock().unwrap().iter().any(|t| t.starts_with("FA0")));
    app.call(
        "transceiver",
        json!({"command": "FA00007150000;", "action": "command"}),
    );
    until(&mut app, "turned", |s| s["dial_hz"] == 7.15e6);
    assert_eq!(place(&mut app).0, 7.149e6);

    // Outside the sound the transceiver is tuned.
    app.look(|s| s.jump_with(14.07e6, Mode::Usb));
    until(&mut app, "asked", |s| {
        s["dial_hz"] == 14.07e6 && s["mode"] == "USB"
    });
    assert!(has(&told, "FA00014070000"));
    app.wait(0.5);
    assert_eq!(place(&mut app), (14.07e6, Mode::Usb));

    // Everything that reads signals works with it.
    app.call(
        "digital",
        json!({"on": true, "mode": "PSK31", "signal_hz": 14.0713e6}),
    );
    let limit = Instant::now() + Duration::from_secs(60);
    loop {
        std::thread::sleep(Duration::from_millis(20));
        app.wait(0.1);
        let state = app.call("digital", json!({}));
        if (state["text"].as_str()).is_some_and(|t| t.contains("DE Q1ABC")) {
            break;
        }
        assert!(Instant::now() < limit, "a text: {state:#}");
    }

    // What is sent goes to the transceiver, and it does not hear itself.
    allow(&mut app);
    app.look(|s| s.key_over(true)).unwrap();
    until(&mut app, "deaf", |s| s["dial_hz"] == 14.07e6);
    app.until("keyed", |s| s["transceiver"]["transmitting"] == true);
    app.wait(0.2);
    assert!(perfect_sdr_engine::sound_card::setting(id).is_quiet);
    app.look(|s| s.stop_over());
    app.until("listens", |_| {
        !perfect_sdr_engine::sound_card::setting(id).is_quiet || {
            std::thread::sleep(Duration::from_millis(20));
            false
        }
    });

    // Morse code of a radio that listens from the other side.
    app.call("set", json!({"values": {SIDEBAND: "LSB"}}));
    app.look(|s| s.set_mode(Mode::Cw));
    until(&mut app, "Morse code", |s| s["mode"] == "CW");
    app.wait(0.2);
    let dial = perfect_sdr_engine::sound_card::setting(id).dial;
    assert_eq!(dial.hz, 14.07e6 + 700.0);

    // Without the transceiver the dial stays where it was.
    app.look(|s| s.toggle(SWITCH));
    app.wait(0.5);
    assert_eq!(state(&mut app)["dial_hz"], 14.07e6);
    unplug(id);
}

/// On every device there is a place to press.
#[gpui::test]
fn it_is_offered_everywhere(cx: &mut TestAppContext) {
    let devices = [Device::Computer, Device::Ipad, Device::Iphone];
    for device in devices {
        let mut app = Running::start_new(cx, device);
        app.look(|s| {
            s.end_welcome();
            s.open_settings("Transceiver");
            // Computer and iPad have it on the Transceiver screen, in Set up.
            if !s.phone.on {
                s.set_up_at(crate::transceiver::SET_UP, "Sound");
            }
            // A phone lists the subjects of the page first.
            s.phone.inside.subject = Some("Receiving");
        });
        app.listen();
        app.wait(0.2);
        let there = app.heard().iter().any(|n| n.name.starts_with(USE));
        assert!(there, "{device:?}");
        // Nothing is guessed.
        app.look(|s| s.press_sound_card());
        let said = notice(&mut app);
        assert!(
            said.starts_with("Choose the sound card"),
            "{device:?}: {said}"
        );
    }
}
