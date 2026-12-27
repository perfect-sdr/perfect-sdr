// SPDX-License-Identifier: MPL-2.0

//! Reads FT8 with the whole app: from made-up stations, and from a radio on the network that sends real signals.

use std::f64::consts::TAU;
use std::io::{Read, Write};
use std::net::{TcpListener, UdpSocket};
use std::time::Duration;

use gpui::TestAppContext;
use perfect_sdr_engine::ft8::{Message, Protocol, START, sound};
use serde_json::{Value, json};

use super::{Device, Running};
use crate::ft8::{READ, REPORT, SHOWN};
use crate::station::{Screen, now};

/// The dial frequency of the made-up band. A usual one of FT4 on a band that every stick receives.
const DIAL: f64 = 144.17e6;
const RATE: u32 = 240_000;

/// Text and tone of each station. They are heard in every slot.
const STATIONS: [(&str, f64); 5] = [
    ("CQ Q1ABC JO62", 700.0),
    ("Q0OWN Q2DEF -07", 1_100.0),
    ("Q5TUV Q3GHI KP20", 1_500.0),
    ("CQ DX Q4JKL PM95", 1_900.0),
    ("Q3GHI Q5TUV RR73", 2_300.0),
];

/// One slot of FT4 in the band of the radio, as cosine and sine. The strength is a part of the full scale.
fn slot() -> Vec<(f32, f32)> {
    let rate = f64::from(RATE);
    let mut band = vec![(0.0, 0.0); (Protocol::Ft4.slot() * rate) as usize];
    for (text, tone) in STATIONS {
        let message = Message::parse(text).unwrap();
        // Moved down again by a turning carrier, so that the mirror is 40 kHz away.
        let up = sound(Protocol::Ft4, &message, tone + 20_000.0, RATE).unwrap();
        let start = (START * rate) as usize;
        for (i, x) in up.iter().enumerate() {
            let (sin, cos) = (-20_000.0 * i as f64 / rate * TAU).sin_cos();
            let to: &mut (f32, f32) = &mut band[start + i];
            to.0 += x * cos as f32 * 0.1;
            to.1 += x * sin as f32 * 0.1;
        }
    }
    band
}

/// An `rtl_tcp` server that sends the band by the clock of this computer.
fn radio() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        let band = slot();
        while let Ok((mut socket, _)) = listener.accept() {
            if socket.write_all(b"RTL0\0\0\0\x05\0\0\0\x1d").is_err() {
                continue;
            }
            let wait = Some(Duration::from_millis(1));
            socket.set_read_timeout(wait).unwrap();
            let (mut rate, mut center, mut done) = (2.4e6, 100e6, now());
            let mut seed = 1u32;
            loop {
                let mut packet = [0; 5];
                if socket.read_exact(&mut packet).is_ok() {
                    let value = f64::from(u32::from_be_bytes(packet[1..].try_into().unwrap()));
                    match packet[0] {
                        1 => center = value,
                        2 => rate = value,
                        _ => {}
                    }
                }
                let count = ((now() - done) * rate) as usize;
                if count < 2000 {
                    continue;
                }
                let shift = (DIAL - center) / rate;
                let mut block = Vec::with_capacity(count * 2);
                for i in 0..count {
                    let time = done + i as f64 / rate;
                    let place = time.rem_euclid(Protocol::Ft4.slot()) * f64::from(RATE);
                    let (re, im) = band[(place as usize).min(band.len() - 1)];
                    let turn = (time * rate).round() * shift;
                    let (sin, cos) = (turn.fract() * TAU).sin_cos();
                    let (sin, cos) = (sin as f32, cos as f32);
                    for part in [re * cos - im * sin, re * sin + im * cos] {
                        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                        let noise = (seed >> 24) as f32 / 32.0 - 4.0;
                        block.push((127.5 + part * 100.0 + noise) as u8);
                    }
                }
                done += count as f64 / rate;
                if socket.write_all(&block).is_err() {
                    break;
                }
            }
        }
    });
    address
}

fn texts(answer: &Value) -> Vec<&str> {
    let heard = answer["heard"].as_array().unwrap();
    heard.iter().map(|h| h["text"].as_str().unwrap()).collect()
}

#[gpui::test]
fn reads_a_band_and_tells_who_was_heard(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let site = UdpSocket::bind("127.0.0.1:0").unwrap();
    site.set_read_timeout(Some(Duration::from_secs(60)))
        .unwrap();
    let address = site.local_addr().unwrap().to_string();
    app.look(|s| (s.ft8.reports.server, s.ft8.reports.wait) = (address, Duration::ZERO));
    let own = json!({"values": {"Callsign": "Q0OWN", "Grid locator": "KN41"}});
    app.call("set", own);
    app.call("radio", json!({"action": "connect", "radio": radio()}));
    app.call("show", json!({"screen": "FT8"}));
    // Nobody is told without being asked for.
    assert!(!app.look(|s| s.is_on(REPORT) || s.is_on(READ)));
    app.call("set", json!({"values": {REPORT: true}}));
    let start = json!({"action": "start", "mode": "FT4", "frequency_hz": DIAL});
    app.call("ft8", start);
    app.until("nothing is read", |s| {
        s["ft8"]["messages"].as_u64() >= Some(STATIONS.len() as u64)
    });
    let answer = app.call("ft8", json!({}));
    assert_eq!(
        (&answer["mode"], &answer["reading"]),
        (&json!("FT4"), &json!(true))
    );
    let read = texts(&answer);
    for (text, _) in STATIONS {
        assert!(read.contains(&text), "{answer:#}");
    }
    let of = |text: &str| {
        let heard = answer["heard"].as_array().unwrap();
        heard.iter().find(|h| h["text"] == text).unwrap().clone()
    };
    let first = of(STATIONS[0].0);
    assert!(
        (first["tone_hz"].as_f64().unwrap() - 700.0).abs() < 6.0,
        "{first}"
    );
    assert!((first["frequency_hz"].as_f64().unwrap() - DIAL - 700.0).abs() < 6.0);
    assert!(first["late_s"].as_f64().unwrap().abs() < 0.8, "{first}");
    assert_eq!(
        (&first["cq"], &first["for_me"]),
        (&json!(true), &json!(false))
    );
    assert_eq!(
        (&first["grid"], &first["worked"]),
        (&json!("JO62"), &json!("never"))
    );
    assert!(
        (first["km"].as_f64().unwrap() - 1_750.0).abs() < 100.0,
        "{first}"
    );
    let second = of(STATIONS[1].0);
    assert_eq!(second["for_me"], true);

    // Those with a place are told at once, the others when they are heard again.
    let mut packet = [0; 2000];
    let mut reader = crate::ft8::reports::tests::Site::default();
    let mut told = Vec::new();
    while told.len() < STATIONS.len() {
        app.wait(0.1);
        let Ok((length, _)) = site.recv_from(&mut packet) else {
            panic!("only {told:?} were told")
        };
        let (receiver, heard) = reader.read(&packet[..length]);
        assert_eq!(
            (&receiver[&2][..], &receiver[&4][..]),
            (&b"Q0OWN"[..], &b"KN41"[..])
        );
        told.extend(
            heard
                .iter()
                .map(|h| String::from_utf8(h[&1].clone()).unwrap()),
        );
        if told.len() < STATIONS.len() {
            let count = app.state()["ft8"]["slots"].as_u64();
            app.until("no other slot", |s| s["ft8"]["slots"].as_u64() > count);
        }
    }
    told.sort();
    assert_eq!(told, ["Q1ABC", "Q2DEF", "Q3GHI", "Q4JKL", "Q5TUV"]);

    // Into the logbook.
    let number = second["number"].clone();
    app.call("ft8", json!({"action": "log", "number": number}));
    let again = app.try_call("ft8", json!({"action": "log", "number": number}));
    assert!(again.unwrap_err().contains("already"));
    let entry = app.look(|s| {
        let id = s.contacts.iter().find(|c| c.call == "Q2DEF").unwrap();
        s.entry(&id.id).unwrap()
    });
    assert_eq!((entry.get("MODE"), entry.get("SUBMODE")), ("MFSK", "FT4"));
    assert_eq!((entry.get("BAND"), entry.get("RST_RCVD")), ("2m", "-07"));
    assert_eq!(entry.get("STATION_CALLSIGN"), "Q0OWN");
    let answer = app.call("ft8", json!({"count": 100}));
    let known = answer["heard"].as_array().unwrap();
    let known = known.iter().find(|h| h["from"] == "Q2DEF").unwrap();
    assert_eq!(known["worked"], "on this band and mode");

    app.call("ft8", json!({"action": "stop"}));
    let slots = app.state()["ft8"]["slots"].clone();
    std::thread::sleep(Duration::from_secs(1));
    app.wait(0.2);
    assert_eq!(app.state()["ft8"]["slots"], slots);
}

/// The made-up stations are there at once, on every device.
#[gpui::test]
fn shows_and_logs_what_is_heard(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = Running::start(cx, device);
        app.call("show", json!({"screen": "FT8"}));
        let error = app.try_call("ft8", json!({"action": "log"})).unwrap_err();
        assert!(error.contains("number"), "{error}");
        app.call(
            "ft8",
            json!({"action": "start", "mode": "FT8", "frequency_hz": 14.074e6}),
        );
        let all = app.call("ft8", json!({"count": 500}));
        let (all, first) = (texts(&all).len(), all["heard"][0].clone());
        assert!(all > 20, "{device:?}: {all}");
        app.call("set", json!({"values": {SHOWN: "CQ"}}));
        let calls = app.call("ft8", json!({"count": 500}));
        assert!(texts(&calls).iter().all(|t| t.starts_with("CQ ")));
        assert!((1..all).contains(&texts(&calls).len()));
        app.call("set", json!({"values": {SHOWN: "All"}}));
        let none = app.call("ft8", json!({"after": first["number"]}));
        assert!(texts(&none).len() < 12);
        // Whoever is chosen is offered to the logbook.
        let before = app.look(|s| s.contacts.len());
        app.look(|s| {
            s.choose_heard(first["number"].as_u64().unwrap());
            s.log_chosen();
        });
        app.wait(0.1);
        assert_eq!(app.look(|s| s.contacts.len()), before + 1, "{device:?}");
        // Another mode has other frequencies.
        app.call("ft8", json!({"mode": "FT4"}));
        let tuned = app.look(|s| {
            let index = s.selected_on(Screen::Ft8);
            (s.receivers[index].frequency, s.is_on(REPORT))
        });
        assert_eq!(tuned, (14.08e6, false));
        app.call("ft8", json!({"action": "clear"}));
        assert!(app.look(|s| s.ft8_chosen().is_none()));
    }
}

/// A click on a callsign in the waterfall chooses its message.
#[gpui::test]
fn the_callsigns_stand_on_the_waterfall(cx: &mut TestAppContext) {
    for device in [Device::Computer, Device::Iphone] {
        let mut app = Running::start(cx, device);
        app.call("show", json!({"screen": "FT8"}));
        app.look(|s| s.read_ft8_at(14.074e6));
        app.wait(0.3);
        let places = app.look(|s| s.ft8.places());
        assert!(places.len() > 5, "{device:?}: {}", places.len());
        let (place, id) = places[3];
        let middle = place.center();
        let click = json!({"action": "click", "x": f32::from(middle.x), "y": f32::from(middle.y)});
        app.call("input", click);
        assert_eq!(
            app.look(|s| s.ft8_chosen().map(|h| h.id)),
            Some(id),
            "{device:?}"
        );
    }
}

/// Reading begins only when somebody wants it, and the reports stay as they were set.
#[gpui::test]
fn does_not_read_after_a_start(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.call("set", json!({"values": {READ: true, REPORT: true}}));
    app.wait(1.0);
    app.look(|s| s.save());
    let home = app.home.clone();
    let mut again = Running::open(cx, Device::Computer, home);
    assert_eq!(
        again.look(|s| (s.is_on(READ), s.is_on(REPORT))),
        (false, true)
    );
}
