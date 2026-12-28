// SPDX-License-Identifier: MPL-2.0

//! The app with a made-up transceiver, which speaks like a Kenwood TS-590 behind a serial port on the network.

use std::collections::BTreeMap;
use std::io::ErrorKind::{TimedOut, WouldBlock};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::TestAppContext;
use perfect_sdr_engine::Voice;
use perfect_sdr_orbit::Location;
use perfect_sdr_wait::arrives;
use serde_json::{Value, json};

use super::{Device, Running};
use crate::orbit::SATELLITES;
use crate::station::{ADDRESSES, Station, now};
use crate::transceiver::FOLLOW;
use crate::transceiver::beside::{SHOWN, SPECTRUM, UPLINK};
use crate::transceiver::send::{ALLOWED, SOUND};

/// Every command that was heard, without the semicolon.
pub type Told = Arc<Mutex<Vec<String>>>;

pub fn radio() -> (String, Told) {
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
        ("TO", "0"),
        ("TN", "00"),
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
                            // Choosing where it receives ends split.
                            if name == "FR" {
                                memory.insert("FT", command[2..].into());
                            }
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
pub fn until(app: &mut Running, what: &str, done: impl Fn(&Value) -> bool) {
    for _ in 0..2_000 {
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

/// WSJT-X and others need the data mode of the radio. To the receiver it is the same as the one for voices.
#[gpui::test]
fn a_data_mode_stays_while_the_radio_follows(cx: &mut TestAppContext) {
    let (mut app, told) = connected(cx);
    let wish = json!({"frequency_hz": 14.074e6, "radio_mode": "usb-d"});
    app.call("transceiver", wish);
    app.call("set", json!({"values": {FOLLOW: "Both ways"}}));
    until(&mut app, "tuned", |s| {
        s["frequency_hz"] == 14.074e6 && s["mode"] == "USB-D"
    });
    app.wait(0.5);
    told.lock().unwrap().clear();
    app.call("receiver", json!({"frequency_hz": 14.080e6, "mode": "USB"}));
    until(&mut app, "it follows", |s| s["frequency_hz"] == 14.080e6);
    let state = app.call("transceiver", json!({}));
    assert_eq!(state["mode"], "USB-D", "{state}");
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

/// The followed satellite is right above, so it moves fast.
#[gpui::test]
fn the_radio_sends_where_the_satellite_hears_it(cx: &mut TestAppContext) {
    let (mut app, told) = connected(cx);
    let grid = app.look(|s| {
        let iss = SATELLITES.iter().position(|s| s.number == 25544).unwrap();
        s.track(iss);
        // Where it will be in a minute, so that it comes closer.
        let below = s.sky.at(iss, now() + 60.0).unwrap();
        Location {
            latitude: below.latitude,
            longitude: below.longitude,
            height: 0.0,
        }
        .grid()
    });
    app.call("set", json!({"values": {"Grid locator": grid}}));
    app.look(|s| {
        let channels = SATELLITES[s.tracked].channels.iter();
        let repeater = channels.clone().find(|c| c.up == "145.990").unwrap();
        s.listen_to_channel(repeater);
    });
    let sent = |told: &Told, name: &str| -> Vec<f64> {
        let told = told.lock().unwrap();
        let numbers = told
            .iter()
            .filter_map(|t| t.strip_prefix(name)?.parse().ok());
        numbers.filter(|hz| *hz > 100e6).collect()
    };
    app.wait(0.5);
    assert!(sent(&told, "FB").is_empty(), "nobody asked for it");
    app.call("set", json!({"values": {UPLINK: "Second frequency"}}));
    until(&mut app, "split", |s| {
        s["controls"]["split"]["value"] == "On"
    });
    until(&mut app, "follows", |_| sent(&told, "FB").len() > 3);
    // The frequency, and nothing about the mode, which may be one for data that no receiver knows.
    let is_mode = |t: &String| ["MD", "DA"].iter().any(|n| t.starts_with(n) && t.len() > 2);
    let modes: Vec<String> = told
        .lock()
        .unwrap()
        .iter()
        .filter(|t| is_mode(t))
        .cloned()
        .collect();
    assert!(modes.is_empty(), "{modes:?}");
    let all = sent(&told, "FB");
    // Lower than its own while it comes closer, and then less and less so.
    assert!(
        all.iter().all(|hz| (145.986e6..145.99e6).contains(hz)),
        "{all:?}"
    );
    assert!(all.is_sorted(), "{all:?}");
    app.call("set", json!({"values": {UPLINK: SHOWN}}));
    until(&mut app, "ended", |s| {
        s["controls"]["split"]["value"] == "Off"
    });

    // A radio that only sends gets back what it had.
    app.call("set", json!({"values": {UPLINK: "Main frequency"}}));
    until(&mut app, "main", |s| {
        s["frequency_hz"].as_f64() > Some(145.9e6)
    });
    app.call("set", json!({"values": {UPLINK: SHOWN}}));
    until(&mut app, "back", |s| s["frequency_hz"] == 7.1e6);
}

/// An IC-7300 on a serial server, which sends its spectrum when it is asked to: one strong signal in the middle.
fn icom() -> (String, Arc<Mutex<Vec<Vec<u8>>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let told = Arc::new(Mutex::new(Vec::new()));
    let heard = told.clone();
    std::thread::spawn(move || {
        while let Ok((mut socket, _)) = listener.accept() {
            let (mut rest, mut buffer, mut shows) = (Vec::new(), [0; 1024], false);
            loop {
                let come = arrives(&socket, Duration::from_millis(40));
                match come.and_then(|()| socket.read(&mut buffer)) {
                    Ok(0) => break,
                    Ok(count) => rest.extend(&buffer[..count]),
                    Err(e) if matches!(e.kind(), WouldBlock | TimedOut) => {}
                    Err(_) => break,
                }
                let mut out = Vec::new();
                while let Some(end) = rest.iter().position(|b| *b == 0xfd) {
                    let frame: Vec<u8> = rest.drain(..=end).collect();
                    let command = &frame[4..frame.len() - 1];
                    heard.lock().unwrap().push(command.to_vec());
                    let answer: &[u8] = match command {
                        [0x03] => &[0x03, 0, 0, 0x10, 0x07, 0],
                        [0x26, 0] => &[0x26, 0, 1, 0, 1],
                        [0x1c, 0] => &[0x1c, 0, 0],
                        [0x27, 0x11, on] => {
                            shows = *on == 1;
                            &[0xfb]
                        }
                        [0x27, 0x10, _] | [5, ..] => &[0xfb],
                        _ => &[0xfa],
                    };
                    out.extend([&[0xfe, 0xfe, 0xe0, 0x94], answer, &[0xfd]].concat());
                }
                if shows {
                    // From 7.0 to 7.2 MHz.
                    let head = [
                        0x27, 0, 0, 1, 1, 0, 0, 0, 0x10, 0x07, 0, 0, 0, 0x10, 0, 0, 0,
                    ];
                    let mut points = [20; 475];
                    points[230..245].fill(150);
                    out.extend([&[0xfe, 0xfe, 0xe0, 0x94], &head[..], &points, &[0xfd]].concat());
                }
                if socket.write_all(&out).is_err() {
                    break;
                }
            }
        }
    });
    (address, told)
}

#[gpui::test]
fn the_spectrum_of_the_radio_is_a_radio(cx: &mut TestAppContext) {
    let (address, told) = icom();
    let mut app = Running::start(cx, Device::Computer);
    app.call(
        "set",
        json!({"values": {"Transceiver connection": "Network", "Transceiver model": "Icom IC-7300",
            "Transceiver address": address}}),
    );
    app.call("transceiver", json!({"action": "connect"}));
    until(&mut app, "connected", |s| s["connected"] == true);
    let place = |s: &Station| {
        (0..ADDRESSES.len()).find(|d| s.address(*d) == "scope:transceiver" && s.radio(*d).is_some())
    };
    assert_eq!(app.look(|s| place(s)), None);
    let on = |app: &mut Running, on: bool| {
        app.call("set", json!({"values": {SPECTRUM: on}}));
    };
    let shown = |app: &mut Running, wanted: bool| {
        for _ in 0..400 {
            std::thread::sleep(Duration::from_millis(20));
            app.wait(0.05);
            if app.look(|s| place(s)).is_some() == wanted {
                return;
            }
        }
        panic!("shown: {wanted}, {:?}", app.look(|s| s.notice.clone()));
    };
    app.call("set", json!({"values": {FOLLOW: "Both ways"}}));
    on(&mut app, true);
    shown(&mut app, true);
    app.wait(1.0);
    app.look(|s| {
        let device = place(s).unwrap();
        let mut own = s.receivers.iter().filter(|r| r.device == device);
        let first = own.next().unwrap();
        assert!(first.muted && first.frequency == 7.1e6);
        assert!(own.all(|r| r.muted));
    });
    // It was not moved by the receiver that came, only by the one who tunes it.
    let is_told = |frame: &[u8]| told.lock().unwrap().iter().any(|t| t.starts_with(frame));
    assert!(!is_told(&[5]) && !is_told(&[6]));
    app.look(|s| s.tune(14.2e6));
    assert_eq!(app.look(|s| s.receiver().unwrap().frequency), 14.2e6);
    app.wait(0.5);
    until(&mut app, "tuned", |_| is_told(&[5, 0, 0, 0x20, 0x14]));
    on(&mut app, false);
    shown(&mut app, false);
    for _ in 0..100 {
        std::thread::sleep(Duration::from_millis(20));
        if told.lock().unwrap().iter().any(|t| t == &[0x27, 0x11, 0]) {
            break;
        }
        app.wait(0.05);
    }
    assert!(told.lock().unwrap().iter().any(|t| t == &[0x27, 0x11, 0]));
    // Nothing of it stays in the list.
    assert!(app.look(|s| (0..ADDRESSES.len()).all(|d| !s.address(d).starts_with("scope:"))));

    // Whoever closes that radio does not want it back.
    on(&mut app, true);
    shown(&mut app, true);
    app.look(|s| s.disconnect(place(s).unwrap()));
    app.wait(1.0);
    std::thread::sleep(Duration::from_millis(300));
    app.wait(1.0);
    assert!(!app.look(|s| s.is_on(SPECTRUM)));
    assert_eq!(app.look(|s| place(s)), None);
}

/// A radio without a spectrum says so instead of showing nothing.
#[gpui::test]
fn not_every_radio_has_a_spectrum(cx: &mut TestAppContext) {
    let (mut app, _) = connected(cx);
    app.look(|s| s.toggle(SPECTRUM));
    // Other things may be told at the same time.
    let mut told = Vec::new();
    for _ in 0..20 {
        app.wait(0.025);
        told.extend(app.look(|s| s.notice.clone()).map(|n| n.0));
    }
    assert!(!app.look(|s| s.is_on(SPECTRUM)));
    assert!(told.iter().any(|t| t.contains("spectrum")), "{told:?}");
}
