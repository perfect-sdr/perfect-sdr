// SPDX-License-Identifier: MPL-2.0

//! The app with a made-up WinKeyer on the network, and with a serial port that only writes down what its wires do.

use std::f64::consts::TAU;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui::TestAppContext;
use perfect_sdr_dsp::morse::Decoder;
use perfect_sdr_dsp::{AUDIO_RATE, CW_PITCH};
use perfect_sdr_rig::Line;
use perfect_sdr_wait::arrives;
use serde_json::json;

use super::on_air::listen;
use super::transceiver::{allow, connected, has, until};
use super::{Device, Running};
use crate::digital;
use crate::station::{Screen, Station};
use crate::transceiver::keyer::*;
use crate::transceiver::send::ALLOWED;
use crate::transceiver::setup::KEYING;

type Seen = Arc<Mutex<Vec<u8>>>;

/// How many bytes follow a command of the WinKeyer.
fn follow(command: u8, next: Option<u8>) -> usize {
    match (command, next) {
        (0, Some(19)) => 3,
        (0, Some(4 | 14 | 15 | 22 | 25)) => 2,
        (0x04 | 0x1b, _) => 2,
        (0x05, _) => 3,
        (0x0f, _) => 15,
        (0x07 | 0x08 | 0x0a | 0x13 | 0x15 | 0x1e | 0x1f, _) => 0,
        _ => 1,
    }
}

/// It sends every letter in no time and tells it. All that it was given is kept.
fn winkeyer() -> (String, Seen) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let seen = Seen::default();
    let kept = seen.clone();
    std::thread::spawn(move || {
        while let Ok((mut socket, _)) = listener.accept() {
            let (mut rest, mut buffer) = (Vec::<u8>::new(), [0; 256]);
            let mut was_busy = false;
            loop {
                let mut say = Vec::new();
                if arrives(&socket, Duration::from_millis(20)).is_ok() {
                    match socket.read(&mut buffer) {
                        Ok(count @ 1..) => rest.extend(&buffer[..count]),
                        _ => break,
                    }
                } else if std::mem::take(&mut was_busy) {
                    say.push(0xc0);
                }
                while let Some(&first) = rest.first() {
                    let is_text = first >= 0x20;
                    let length = match is_text {
                        true => 1,
                        false => 1 + follow(first, rest.get(1).copied()),
                    };
                    if rest.len() < length {
                        break;
                    }
                    let command: Vec<u8> = rest.drain(..length).collect();
                    if command == [0, 2] {
                        say.push(23);
                    }
                    if is_text || command == [0x0b, 1] {
                        was_busy = true;
                        say.push(0xc4);
                    }
                    if is_text {
                        say.push(first);
                    }
                    kept.lock().unwrap().extend(command);
                }
                if !say.is_empty() && socket.write_all(&say).is_err() {
                    break;
                }
            }
        }
    });
    (address, seen)
}

fn saw(seen: &Seen, part: &[u8]) -> bool {
    let seen = seen.lock().unwrap();
    seen.windows(part.len()).any(|w| w == part)
}

/// An SDR on a band where one may send, and no transceiver.
fn with_receiver(cx: &mut TestAppContext, device: Device, hz: f64, mode: &str) -> Running {
    let mut app = Running::start(cx, device);
    let address = super::digital::radio(Vec::new());
    app.call("radio", json!({"action": "connect", "radio": address}));
    listen(&mut app, hz, mode);
    app
}

fn set(app: &mut Running, values: serde_json::Value) {
    app.call("set", json!({"values": values}));
    app.wait(0.1);
}

fn morse(app: &mut Running, text: &str) -> Result<(), String> {
    let wish = json!({"action": "morse", "text": text});
    app.try_call("transceiver", wish).map(|_| ())
}

#[gpui::test]
fn a_winkeyer_sends_without_a_transceiver(cx: &mut TestAppContext) {
    let (address, seen) = winkeyer();
    let mut app = with_receiver(cx, Device::Computer, 28.05e6, "CW");
    set(&mut app, json!({CW_WAY: "WinKeyer", WINKEYER: true}));
    let words = app.look(|s| s.keyer_state().words);
    assert!(words.contains("port of the WinKeyer"), "{words}");
    set(&mut app, json!({PORT: address, "Paddle mode": "Bug"}));
    until(&mut app, "connected", |s| s["keyer"]["connected"] == true);
    let words = app.look(|s| s.keyer_state().words);
    assert_eq!(words, "WinKeyer, version 23");

    let error = morse(&mut app, "TEST").unwrap_err();
    assert!(error.contains(ALLOWED), "{error}");
    allow(&mut app);
    morse(&mut app, "CQ DE Q0AAA").unwrap();
    until(&mut app, "sent", |s| {
        let sent = s["keyer"]["sent"].as_str().unwrap();
        sent.contains("CQ DE Q0AAA") && s["keyer"]["sending"] == false
    });
    assert!(saw(&seen, b"Q0AAA"));

    // Tune holds the key until it is pressed again.
    app.call("transceiver", json!({"action": "tune"}));
    until(&mut app, "key down", |s| {
        s["keyer"]["tuning"] == true && saw(&seen, &[0x0b, 1])
    });
    app.look(Station::tune_keyer);
    until(&mut app, "key up", |s| {
        s["keyer"]["sending"] == false && saw(&seen, &[0x0b, 0])
    });

    // Where nobody may send nothing is keyed.
    listen(&mut app, 27.2e6, "CW");
    let error = morse(&mut app, "TEST").unwrap_err();
    assert!(error.contains("ham bands"), "{error}");

    app.look(|s| s.toggle(WINKEYER));
    until(&mut app, "goodbye", |s| {
        s["keyer"]["connected"] == false && seen.lock().unwrap().ends_with(&[0, 3])
    });
}

#[gpui::test]
fn it_connects_by_itself_only_if_wanted(cx: &mut TestAppContext) {
    let (address, _seen) = winkeyer();
    let mut app = Running::start(cx, Device::Computer);
    set(
        &mut app,
        json!({CW_WAY: "WinKeyer", PORT: address, WINKEYER: true}),
    );
    // So long until the settings are written.
    app.wait(1.2);
    let mut again = app.start_again(cx);
    assert!(!again.look(|s| s.is_on(WINKEYER)));
    set(&mut again, json!({ITSELF: true}));
    again.wait(1.2);
    let mut again = again.start_again(cx);
    until(&mut again, "connected", |s| s["keyer"]["connected"] == true);
}

/// What the wire of a made-up port has done, as Morse code that is read again.
fn read(port: &str, line: Line) -> String {
    let noted = NOTED.lock().unwrap();
    let changes = noted.iter().filter(|n| n.0 == port && n.2 == line);
    let changes: Vec<(Instant, bool)> = changes.map(|n| (n.1, n.3)).collect();
    let begin = changes[0].0;
    let (mut levels, mut now) = (vec![false; AUDIO_RATE as usize / 2], false);
    let before = levels.len();
    for (at, on) in changes {
        let place = (at - begin).as_secs_f64() * f64::from(AUDIO_RATE);
        levels.resize(before.max(before + place as usize), now);
        now = on;
    }
    assert!(!now, "the key is still down");
    levels.resize(levels.len() + 3 * AUDIO_RATE as usize, false);
    let mut phase = 0.0f64;
    let sound = levels.into_iter().map(|on| {
        phase += TAU * CW_PITCH / f64::from(AUDIO_RATE);
        if on { 0.5 * phase.sin() as f32 } else { 0.0 }
    });
    let sound: Vec<f32> = sound.collect();
    let mut decoder = Decoder::new();
    sound.chunks(960).for_each(|part| decoder.process(part));
    decoder.reading().text.clone()
}

#[gpui::test]
fn a_serial_line_keys_morse_code(cx: &mut TestAppContext) {
    // How even the keying is on a real clock is measured in `crates/rig/tests/keyline.rs`. Here the app has to hand
    // over the right text and wires, which a computer that is busy with a thousand other tests must not garble.
    let port = format!("{EXACT}for Morse code");
    let mut app = with_receiver(cx, Device::Computer, 28.05e6, "CW");
    set(&mut app, json!({CW_WAY: "Serial line"}));
    let words = app.look(|s| s.keyer_state().words);
    assert!(words.contains("port of the keying line"), "{words}");
    set(
        &mut app,
        json!({LINE_PORT: port, USE_PTT: true, PTT_LINE: "RTS", LEAD: "100 ms"}),
    );
    until(&mut app, "ready", |s| s["keyer"]["connected"] == true);
    allow(&mut app);
    morse(&mut app, "CQ CQ DE Q1ABC Q1ABC").unwrap();
    let held = |port: &str, line| {
        let noted = NOTED.lock().unwrap();
        let mut of_port = noted.iter().rev().filter(|n| n.0 == port && n.2 == line);
        of_port.next().is_some_and(|n| n.3)
    };
    let keyed = |port: &str| {
        NOTED
            .lock()
            .unwrap()
            .iter()
            .any(|n| n.0 == port && n.2 == Line::Dtr && n.3)
    };
    until(&mut app, "sending", |_| keyed(&port));
    until(&mut app, "sent", |s| s["keyer"]["sending"] == false);
    let text = read(&port, Line::Dtr);
    assert!(text.contains("CQ CQ DE Q1ABC Q1ABC"), "{text}");
    assert!(!held(&port, Line::Rts));
    // The key of the radio came first, by the time that was set.
    let first = |line| {
        let noted = NOTED.lock().unwrap();
        let mut on = noted.iter().filter(|n| n.0 == port && n.2 == line && n.3);
        on.next().unwrap().1
    };
    let lead = (first(Line::Dtr) - first(Line::Rts)).as_secs_f64();
    assert!((0.099..0.101).contains(&lead), "{lead}");

    // Whoever switches the permission off ends it in the middle. That is in the time of the computer again.
    let port = format!("{MADE_UP}for Morse code that is stopped");
    set(&mut app, json!({LINE_PORT: port}));
    until(&mut app, "ready", |s| s["keyer"]["connected"] == true);
    let held = |line| held(&port, line);
    morse(&mut app, "A TEXT THAT IS LONG ENOUGH TO BE STOPPED").unwrap();
    until(&mut app, "keyed", |_| held(Line::Rts));
    assert!(app.look(|s| s.is_over()));
    app.look(|s| s.toggle(ALLOWED));
    until(&mut app, "let go", |s| {
        s["keyer"]["sending"] == false && !held(Line::Rts)
    });
    assert!(!held(Line::Dtr));
}

#[gpui::test]
fn the_transceiver_is_keyed_around_rtty(cx: &mut TestAppContext) {
    let port = format!("{MADE_UP}for RTTY");
    let (mut app, told) = connected(cx);
    set(
        &mut app,
        json!({FSK_WAY: "Serial line", LINE_PORT: port, digital::MODE: "RTTY 75"}),
    );
    until(&mut app, "ready", |s| s["keyer"]["connected"] == true);
    allow(&mut app);
    let is_keyed = || told.lock().unwrap().iter().any(|t| t.starts_with("TX"));
    let changes = || {
        let noted = NOTED.lock().unwrap();
        noted.iter().filter(|n| n.0 == port && n.3).count()
    };
    app.call(
        "transceiver",
        json!({"action": "rtty", "text": "RYRYRY DE Q1ABC"}),
    );
    assert_eq!(changes(), 0);
    until(&mut app, "wire", |_| changes() > 0);
    assert!(is_keyed() && !has(&told, "RX"));
    until(&mut app, "sent", |s| {
        s["keyer"]["sending"] == false && s["transmitting"] == false
    });
    assert!(has(&told, "RX"));
    let sent = app.look(|s| s.keyer_state().echo);
    assert!(sent.contains("RYRYRY DE Q1ABC"), "{sent}");

    // Other modes cannot go that way.
    set(&mut app, json!({digital::MODE: "PSK31"}));
    assert!(!app.look(|s| s.fsk_way()));
    let wish = json!({"action": "rtty", "text": "RY"});
    assert!(app.try_call("transceiver", wish).is_err());
}

#[gpui::test]
fn a_box_sets_its_lines(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    set(&mut app, json!({BOX: "RIGblaster Advantage"}));
    let options = app.look(|s| [CW_WAY, FSK_WAY, CW_LINE, FSK_LINE, PTT_LINE].map(|o| s.option(o)));
    assert_eq!(options, ["Serial line", "Serial line", "DTR", "DTR", "RTS"]);
    set(&mut app, json!({BOX: "microHAM"}));
    let options = app.look(|s| [CW_WAY, FSK_WAY, FSK_LINE].map(|o| s.option(o)));
    assert_eq!(options, ["WinKeyer", "Serial line", "TX data"]);
    set(&mut app, json!({BOX: "SignaLink USB"}));
    let options = app.look(|s| [CW_WAY, FSK_WAY, KEYING].map(|o| s.option(o)));
    assert_eq!(options, ["None", "None", "VOX"]);
}

#[gpui::test]
fn everything_about_keyers_can_be_pressed(cx: &mut TestAppContext) {
    for device in [Device::Computer, Device::Ipad, Device::Iphone] {
        let (address, _seen) = winkeyer();
        let mut own = TestAppContext::single();
        let mut app = with_receiver(&mut own, device, 28.05e6, "CW");
        let port = format!("{MADE_UP}{device:?}");
        set(
            &mut app,
            json!({CW_WAY: "WinKeyer", FSK_WAY: "Serial line", WINKEYER: true, PORT: address, LINE_PORT: port}),
        );
        app.look(|s| s.open_settings(PAGE));
        app.press(41, |s| {
            s.show(Screen::Receive);
            s.popup = None;
            s.open_settings(PAGE);
        });
        drop(app);
        own.quit();
    }
    cx.run_until_parked();
}
