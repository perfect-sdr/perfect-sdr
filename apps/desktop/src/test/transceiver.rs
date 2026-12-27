// SPDX-License-Identifier: MPL-2.0

//! The app with a made-up transceiver, which speaks like a Kenwood TS-590 behind a serial port on the network.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::TestAppContext;
use perfect_sdr_engine::Voice;
use serde_json::{Value, json};

use super::{Device, Running};
use crate::station::now;
use crate::transceiver::send::{ALLOWED, SOUND};

/// Every command that was heard, without the semicolon.
pub type Told = Arc<Mutex<Vec<String>>>;

fn radio() -> (String, Told) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let told = Told::default();
    let heard = told.clone();
    let mut memory: BTreeMap<&str, String> = [
        ("ID", "021"),
        ("FA", "00007100000"),
        ("FB", "00007150000"),
        ("MD", "1"),
        ("DA", "0"),
        ("FT", "0"),
        ("FR", "0"),
        ("SM0", "0015"),
        ("AG0", "128"),
        ("PC", "050"),
        ("NB", "0"),
        ("GC", "1"),
        ("KY", "0"),
    ]
    .map(|(k, v)| (k, v.to_string()))
    .into();
    std::thread::spawn(move || {
        let mut sends = false;
        while let Ok((mut socket, _)) = listener.accept() {
            let (mut rest, mut buffer) = (String::new(), [0; 1024]);
            while let Ok(count @ 1..) = socket.read(&mut buffer) {
                rest += &String::from_utf8_lossy(&buffer[..count]);
                while let Some(end) = rest.find(';') {
                    let command: String = rest.drain(..=end).collect();
                    let command = command.trim_end_matches(';');
                    heard.lock().unwrap().push(command.into());
                    let known = memory.keys().copied().find(|k| command.starts_with(k));
                    let answer = match (command, known) {
                        ("TX" | "TX0" | "TX1" | "RX", _) => {
                            sends = command != "RX";
                            continue;
                        }
                        ("IF", _) => {
                            let sends = u8::from(sends);
                            let (hz, mode) = (&memory["FA"], &memory["MD"]);
                            format!("IF{hz}     +0000000000{sends}{mode}000000 ;")
                        }
                        (_, Some(name)) if name == command => format!("{name}{};", memory[name]),
                        (_, Some("KY")) => continue,
                        (_, Some(name)) => {
                            memory.insert(name, command[name.len()..].into());
                            continue;
                        }
                        _ => "?;".into(),
                    };
                    if socket.write_all(answer.as_bytes()).is_err() {
                        break;
                    }
                }
            }
        }
    });
    (address, told)
}

pub fn has(told: &Told, command: &str) -> bool {
    told.lock().unwrap().iter().any(|t| t == command)
}

/// The app with the made-up radio, connected.
pub fn connected(cx: &mut TestAppContext) -> (Running, Told) {
    let (address, told) = radio();
    let mut app = Running::start(cx, Device::Computer);
    app.call(
        "set",
        json!({"values": {"Transceiver connection": "Network", "Transceiver model": "Kenwood TS-590S"}}),
    );
    // It says what is missing.
    let state = app.call("transceiver", json!({"action": "connect"}));
    let words = state["status"].as_str().unwrap();
    assert!(words.contains("address"), "{words}");
    app.call("set", json!({"values": {"Transceiver address": address}}));
    app.until("connected", |s| {
        s["transceiver"]["connected"] == true && s["transceiver"]["frequency_hz"] == 7.1e6
    });
    (app, told)
}

/// Waits until the tool says this about the radio.
#[track_caller]
fn until(app: &mut Running, what: &str, done: impl Fn(&Value) -> bool) {
    for _ in 0..400 {
        std::thread::sleep(Duration::from_millis(20));
        app.wait(0.05);
        if done(&app.call("transceiver", json!({}))) {
            return;
        }
    }
    let state = app.call("transceiver", json!({}));
    panic!("{what}: {state:#}");
}

/// Only a person can do this.
pub fn allow(app: &mut Running) {
    app.look(|s| s.toggle(ALLOWED));
    app.wait(0.1);
}

#[gpui::test]
fn a_radio_is_controlled(cx: &mut TestAppContext) {
    let (mut app, told) = connected(cx);
    app.call(
        "transceiver",
        json!({"frequency_hz": 14.074e6, "radio_mode": "usb-d"}),
    );
    until(&mut app, "tuned", |s| {
        s["frequency_hz"] == 14.074e6 && s["mode"] == "USB-D"
    });
    app.call("transceiver", json!({"control": "agc", "value": "Fast"}));
    app.call(
        "transceiver",
        json!({"control": "Noise blanker", "value": "1"}),
    );
    until(&mut app, "set", |s| {
        s["controls"]["agc"]["value"] == "Fast" && s["controls"]["nb"]["value"] == "1"
    });
    for wrong in [
        json!({"control": "agc", "value": "sometimes"}),
        json!({"control": "coffee", "value": "on"}),
        json!({"radio_mode": "XYZ"}),
        json!({"action": "command"}),
        json!({"action": "command", "macro": "none"}),
        json!({"action": "dance"}),
        json!({"frequency_hz": 5}),
    ] {
        assert!(
            app.try_call("transceiver", wrong.clone()).is_err(),
            "{wrong}"
        );
    }

    app.call(
        "transceiver",
        json!({"action": "save_macro", "macro": "Low power", "command": "PC005;"}),
    );
    app.call(
        "transceiver",
        json!({"action": "command", "macro": "low power"}),
    );
    until(&mut app, "macro", |_| has(&told, "PC005"));
    app.call(
        "transceiver",
        json!({"action": "command", "command": "FA;"}),
    );
    until(&mut app, "answer", |s| {
        s["last_command"]
            .as_str()
            .is_some_and(|a| a.contains("FA00014074000"))
    });
    // The search finds what this radio can do.
    let found = app.call("search", json!({"text": "Low power"}));
    let names = found["functions"].to_string();
    assert!(names.contains("Transceiver macro: Low power"), "{names}");
    app.call(
        "transceiver",
        json!({"action": "delete_macro", "macro": "Low power"}),
    );
    let state = app.call("transceiver", json!({}));
    assert_eq!(state["macros"], json!([]));
}

#[gpui::test]
fn nothing_is_sent_without_the_person(cx: &mut TestAppContext) {
    let (mut app, told) = connected(cx);
    app.look(|s| s.texts.insert(SOUND, "test:radio".into()));
    let tries = [
        json!({"action": "transmit"}),
        json!({"action": "morse", "text": "TEST"}),
    ];
    for wish in &tries {
        let error = app.try_call("transceiver", wish.clone()).unwrap_err();
        assert!(error.contains(ALLOWED), "{error}");
    }
    let sound = app.look(|s| s.send_over("Test", Voice::Samples(vec![0.5; 4800]), None));
    assert!(sound.is_err());
    // Not even a program that presses the switch.
    let set = app.try_call("set", json!({"values": {ALLOWED: true}}));
    assert!(set.unwrap_err().contains("person"));
    let _ = app.try_call("search", json!({"run": ALLOWED}));
    assert!(!app.look(|s| s.is_on(ALLOWED)));
    // A command that would key the radio is not passed on.
    app.call(
        "transceiver",
        json!({"action": "command", "command": "TX;"}),
    );
    until(&mut app, "refused", |s| {
        s["last_command"]
            .as_str()
            .is_some_and(|a| a.contains("not switched on"))
    });
    assert!(!told.lock().unwrap().iter().any(|t| t.starts_with("TX")));

    // It is off again after a restart, whatever the file of the settings says.
    allow(&mut app);
    let home = app.home.clone();
    app.look(|s| s.save());
    drop(app);
    std::fs::create_dir_all(&home).unwrap();
    let mut second = TestAppContext::single();
    let mut again = Running::open(&mut second, Device::Computer, home);
    assert!(!again.look(|s| s.is_on(ALLOWED)));
    second.quit();
}

#[gpui::test]
fn sound_goes_out_while_the_radio_is_keyed(cx: &mut TestAppContext) {
    let (mut app, told) = connected(cx);
    allow(&mut app);
    let voice = || Voice::Samples(vec![0.5; 24_000]);
    let error = app
        .look(|s| s.send_over("Test", voice(), None))
        .unwrap_err();
    assert!(error.contains("sound card"), "{error}");
    app.look(|s| s.texts.insert(SOUND, "test:radio".into()));
    app.look(|s| s.send_over("Test", voice(), None)).unwrap();
    assert!(app.look(|s| s.send_over("Second", voice(), None)).is_err());
    until(&mut app, "on air", |s| {
        s["transmitting"] == true
            && s["sending"]
                .as_str()
                .is_some_and(|w| w.starts_with("On air"))
    });
    until(&mut app, "ended", |s| {
        s["transmitting"] == false && s["sending"].is_null()
    });
    assert!(has(&told, "TX1") && has(&told, "RX"));

    // At a time that was given, as digital modes need it.
    let at = now() + 1.0;
    app.look(|s| s.send_over("Slot", voice(), Some(at)))
        .unwrap();
    until(&mut app, "slot", |s| {
        s["sending"]
            .as_str()
            .is_some_and(|w| w.starts_with("On air"))
    });
    assert!(now() >= at);
    app.call("transceiver", json!({"action": "stop"}));
    until(&mut app, "stopped", |s| s["transmitting"] == false);

    // No microphone for programs, and none on this computer.
    assert!(app.look(|s| s.speak_over()).is_ok());
    let mut notice = None;
    for _ in 0..200 {
        std::thread::sleep(Duration::from_millis(10));
        app.wait(0.025);
        notice = app.look(|s| s.notice.clone());
        if notice.is_some() {
            break;
        }
    }
    let notice = notice.unwrap().0;
    assert!(notice.contains("microphone"), "{notice}");
}

#[gpui::test]
fn the_key_and_morse_code(cx: &mut TestAppContext) {
    let (mut app, told) = connected(cx);
    allow(&mut app);
    app.call("transceiver", json!({"action": "transmit"}));
    until(&mut app, "keyed", |s| s["transmitting"] == true);
    // Switching it off ends everything.
    app.look(|s| s.toggle(ALLOWED));
    until(&mut app, "let go", |s| {
        s["transmitting"] == false && s["sending"].is_null()
    });
    assert!(has(&told, "RX"));
    allow(&mut app);
    app.call(
        "transceiver",
        json!({"action": "morse", "text": "CQ Q0TEST"}),
    );
    until(&mut app, "sent", |_| {
        let told = told.lock().unwrap();
        told.iter().any(|t| t.starts_with("KY CQ Q0TEST"))
    });
    until(&mut app, "done", |s| s["sending"].is_null());
}

/// Every page that shows the radio can be pressed anywhere.
#[gpui::test]
fn everything_about_the_radio_can_be_pressed(cx: &mut TestAppContext) {
    for device in [Device::Computer, Device::Ipad, Device::Iphone] {
        let (address, _) = radio();
        let mut own = TestAppContext::single();
        let mut app = Running::start(&mut own, device);
        app.call(
            "set",
            json!({"values": {"Transceiver connection": "Network", "Transceiver model": "Kenwood TS-590S",
                "Transceiver address": address}}),
        );
        app.call("transceiver", json!({"action": "connect"}));
        app.until("connected", |s| s["transceiver"]["connected"] == true);
        app.look(|s| {
            let controls = s.transceiver_functions().len();
            assert!(controls > 20, "{controls}");
        });
        app.press(60, |s| s.open_transceiver());
        own.quit();
    }
    let _ = cx;
}
