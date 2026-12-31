// SPDX-License-Identifier: MPL-2.0

//! Reads FT8 with the whole app: from made-up stations, and from a radio on the network that sends real signals.

use std::cell::RefCell;
use std::f64::consts::TAU;
use std::io::{Read, Write};
use std::net::{TcpListener, UdpSocket};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui::TestAppContext;
use perfect_sdr_dsp::Complex32;
use perfect_sdr_engine::ft8::{Message, Protocol, START, sound};
use perfect_sdr_engine::pluto::made_up::{MadeUp, Setup, Sky};
use perfect_sdr_wait::arrives;
use serde_json::{Value, json};

use super::{Device, Running, transceiver};
use crate::contact_guide::{At, KINDS};
use crate::ft8::send::{CALL, TEXT, TURN};
use crate::ft8::{READ, REPORT, SHOWN};
use crate::station::{Screen, now};
use crate::transceiver::send::SOUND;
use crate::transmit::{ON_AIR, REPEATER};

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
            let (mut rate, mut center) = (2.4e6, 100e6);
            // Whole samples are counted: seconds since 1970 are too coarse for them.
            let (mut begin, mut done) = (now(), 0u64);
            let mut seed = 1u32;
            loop {
                let mut packet = [0; 5];
                let come = arrives(&socket, Duration::from_millis(1));
                if come.and_then(|()| socket.read_exact(&mut packet)).is_ok() {
                    let value = f64::from(u32::from_be_bytes(packet[1..].try_into().unwrap()));
                    match packet[0] {
                        1 => center = value,
                        2 => (rate, begin, done) = (value, now(), 0),
                        _ => {}
                    }
                }
                let count = (((now() - begin) * rate) as u64).saturating_sub(done);
                if count < 2000 {
                    continue;
                }
                let first = begin.rem_euclid(Protocol::Ft4.slot());
                let shift = (DIAL - center) / rate;
                let mut block = Vec::with_capacity(count as usize * 2);
                for i in done..done + count {
                    let time = first + i as f64 / rate;
                    let place = time.rem_euclid(Protocol::Ft4.slot()) * f64::from(RATE);
                    let (re, im) = band[(place as usize).min(band.len() - 1)];
                    let turn = i as f64 * shift;
                    let (sin, cos) = (turn.fract() * TAU).sin_cos();
                    let (sin, cos) = (sin as f32, cos as f32);
                    for part in [re * cos - im * sin, re * sin + im * cos] {
                        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                        let noise = (seed >> 24) as f32 / 32.0 - 4.0;
                        block.push((127.5 + part * 100.0 + noise) as u8);
                    }
                }
                done += count;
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
    // On a slow computer one is lost now and then, and is read in a later slot.
    let limit = Instant::now() + Duration::from_secs(240);
    let answer = loop {
        app.wait(0.5);
        std::thread::sleep(Duration::from_millis(100));
        let answer = app.call("ft8", json!({}));
        let all = STATIONS
            .iter()
            .all(|(text, _)| texts(&answer).contains(text));
        if all || Instant::now() > limit {
            break answer;
        }
    };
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
    // It is sent strongly.
    assert!(first["snr_db"].as_f64().unwrap() > 0.0, "{first}");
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
    let mut told: Vec<String> = Vec::new();
    let senders = ["Q1ABC", "Q2DEF", "Q3GHI", "Q4JKL", "Q5TUV"];
    let is_missing = |told: &[String]| senders.iter().any(|s| !told.iter().any(|t| t == s));
    while is_missing(&told) {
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
        if is_missing(&told) {
            let count = app.state()["ft8"]["slots"].as_u64();
            app.until("no other slot", |s| s["ft8"]["slots"].as_u64() > count);
        }
    }
    // Each only once an hour.
    let count = told.len();
    told.sort();
    told.dedup();
    assert_eq!(told.len(), count, "{told:?}");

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
        // Right after a turn a low waterfall has only a few of them.
        assert!(places.len() > 1, "{device:?}: {}", places.len());
        let (place, id) = places[places.len() / 2];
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

/// What the other station sends, and in which slot of FT4.
type Said = Arc<Mutex<Option<(u64, String)>>>;

fn slot_now() -> (u64, f64) {
    let slots = now() / Protocol::Ft4.slot();
    (slots as u64, slots.fract() * Protocol::Ft4.slot())
}

/// What the antenna hears: some noise, and the other station by the clock of this computer.
fn sky(said: Said, tone: f64) -> Sky {
    let mut last = String::new();
    let mut sound_of = Vec::new();
    let mut time = 0.0;
    let mut seed = 1u32;
    Box::new(move |rate, center, count| {
        // The blocks come evenly, but not exactly.
        if (now() - time).abs() > 0.2 {
            time = now();
        }
        let begin = time;
        time += count as f64 / f64::from(rate);
        let said = said.lock().unwrap().clone();
        let place = said.map(|(slot, text)| {
            if text != last {
                let message = Message::parse(&text).unwrap();
                // Slow, and drawn out below.
                sound_of = sound(Protocol::Ft4, &message, tone, 48_000).unwrap();
                last = text;
            }
            begin - slot as f64 * Protocol::Ft4.slot() - START
        });
        let shift = (DIAL - center) / f64::from(rate);
        (0..count)
            .map(|i| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let noise = (seed >> 16) as f32 / 65_536.0 - 0.5;
                let at = place.map_or(-1.0, |p| (p + i as f64 / f64::from(rate)) * 48_000.0);
                let x = match at >= 0.0 {
                    true => sound_of.get(at as usize).copied().unwrap_or(0.0),
                    false => 0.0,
                };
                let turn = (begin * f64::from(rate)).round() + i as f64;
                let (sin, cos) = ((turn * shift).fract() * TAU).sin_cos();
                Complex32::new(
                    x * 0.05 * cos as f32 + noise * 0.01,
                    x * 0.05 * sin as f32 - noise * 0.01,
                )
            })
            .collect()
    })
}

/// A whole contact in FT4 on the air of a made-up Pluto: a call, an answer, both reports and the end.
#[gpui::test]
fn calls_and_makes_a_whole_contact(cx: &mut TestAppContext) {
    let said = Said::default();
    let radio = MadeUp::start(Setup {
        echo: 0.5,
        sky: Some(sky(said.clone(), 900.0)),
        ..Setup::default()
    })
    .unwrap();
    let mut app = Running::start(cx, Device::Computer);
    app.call("show", json!({"screen": "FT8"}));
    // Without a callsign nobody can call.
    let refused = app.try_call("ft8", json!({"action": "call"})).unwrap_err();
    assert!(refused.contains("callsign"), "{refused}");
    let own = json!({"values": {"Callsign": "Q0OWN", "Grid locator": "KN41"}});
    app.call("set", own);
    app.call(
        "radio",
        json!({"action": "connect", "radio": radio.address()}),
    );
    app.until("no transmitter", |s| {
        s["test_transmission"]["has_transmitter"] == json!(true)
    });
    // The way of a repeater on the Listen screen is not for this one.
    app.look(|s| s.send_there(REPEATER));
    app.call(
        "ft8",
        json!({"action": "start", "mode": "FT4", "frequency_hz": DIAL}),
    );
    app.look(|s| s.toggle(ON_AIR));
    app.wait(0.1);
    assert!(app.look(|s| s.sends_on_air()));
    assert!(radio.is_silent());

    // The contact guide is open at the other side, and turns to this one.
    let ft8 = KINDS.iter().position(|k| k.name == "FT8 and FT4").unwrap();
    app.look(|s| s.show_in_guide(At::Kind(ft8, 1)));
    let answer = app.call("ft8", json!({"action": "call", "tone_hz": 1_800.0}));
    let sending = &answer["sending"];
    assert_eq!(
        (&sending["running"], &sending["message"]),
        (&json!(true), &json!("CQ Q0OWN KN41"))
    );
    app.wait(0.1);
    assert_eq!(app.look(|s| s.contact_guide.at), At::Kind(ft8, 0));
    let page = app.call("contact_guide", json!({"page": "FT8 and FT4"}));
    let now = |page: &Value| {
        let steps = page["steps"].as_array().unwrap();
        steps.iter().position(|s| s["now"] == json!(true))
    };
    // Calling, or listening for an answer.
    assert!(matches!(now(&page), Some(1 | 2)), "{page:#}");
    assert_eq!(page["steps"][1]["says"], "CQ Q0OWN KN41");
    // The other station answers what it hears in the slot after ours, and says it again if we do.
    let talk = [
        ("CQ Q0OWN KN41", "Q0OWN Q1ABC JO62"),
        ("Q1ABC Q0OWN RR73", "Q0OWN Q1ABC 73"),
        ("Q1ABC Q0OWN ", "Q0OWN Q1ABC R-05"),
    ];
    let sent = RefCell::new(Vec::<String>::new());
    app.until("it does not end", |s| {
        let sending = &s["ft8"]["sending"];
        if sending["now"] == json!(true) {
            let ours = sending["message"].as_str().unwrap();
            let theirs = talk.iter().find(|t| ours.starts_with(t.0)).unwrap().1;
            *said.lock().unwrap() = Some((slot_now().0 + 1, theirs.into()));
            let mut sent = sent.borrow_mut();
            if sent.last().is_none_or(|last| last != ours) {
                sent.push(ours.into());
            }
        }
        sending["running"] == json!(false)
    });
    app.until("it goes on", |_| radio.is_silent());
    let sent = sent.into_inner();
    let page = app.call("contact_guide", json!({"page": "FT8 and FT4"}));
    assert_eq!(now(&page), None, "it is over");
    let steps = ["CQ Q0OWN KN41", "Q1ABC Q0OWN ", "Q1ABC Q0OWN RR73"];
    let is_step = |(sent, step): (&String, &str)| sent.starts_with(step);
    assert!(
        sent.len() == 3 && sent.iter().zip(steps).all(is_step),
        "{sent:?}"
    );

    // The own signal came back, so it was in its slot and at its place.
    let answer = app.call("ft8", json!({"count": 100}));
    let heard = answer["heard"].as_array().unwrap();
    let ours: Vec<_> = heard.iter().filter(|h| h["from"] == "Q0OWN").collect();
    // A busy computer may miss some of what this radio hears.
    assert!(!ours.is_empty(), "{answer:#}");
    for own in ours {
        // Some of this is the way through the made-up radio, which takes longer on a busy computer.
        assert!(own["late_s"].as_f64().unwrap().abs() < 2.5, "{own}");
        assert!(
            (own["tone_hz"].as_f64().unwrap() - 1_800.0).abs() < 15.0,
            "{own}"
        );
    }
    let entry = app.look(|s| {
        let all: Vec<_> = s.contacts.iter().filter(|c| c.call == "Q1ABC").collect();
        assert_eq!(all.len(), 1);
        s.entry(&all[0].id).unwrap()
    });
    assert_eq!((entry.get("SUBMODE"), entry.get("BAND")), ("FT4", "2m"));
    assert_eq!(
        (entry.get("RST_RCVD"), entry.get("GRIDSQUARE")),
        ("-05", "JO62")
    );
    assert!(!entry.get("RST_SENT").is_empty());

    // Escape ends it in the middle of a message, and no other one follows.
    app.call("ft8", json!({"action": "call"}));
    app.until("it does not call", |s| {
        s["ft8"]["sending"]["now"] == json!(true) && !radio.is_silent()
    });
    app.call("input", json!({"action": "key", "text": "escape"}));
    app.until("it goes on", |s| {
        radio.is_silent() && s["ft8"]["sending"]["running"] == json!(false)
    });
    assert!(app.look(|s| s.sends_on_air()));

    // The same if the switch is turned off, which ends what is on the air.
    app.call("ft8", json!({"action": "call"}));
    app.until("it does not call", |_| !radio.is_silent());
    app.look(|s| s.toggle(ON_AIR));
    app.until("it goes on", |s| {
        radio.is_silent() && s["ft8"]["sending"]["running"] == json!(false)
    });
}

/// Without a transmitter one message goes into a recording, on every device, and nothing into the logbook.
#[gpui::test]
fn tries_a_message_in_a_recording(cx: &mut TestAppContext) {
    for device in [Device::Computer, Device::Iphone] {
        let mut app = Running::start(cx, device);
        let own = json!({"values": {"Callsign": "Q0OWN", "Grid locator": "KN41", CALL: "DX"}});
        app.call("set", own);
        app.call("show", json!({"screen": "FT8"}));
        let start = json!({"action": "start", "mode": "FT4", "frequency_hz": 14.08e6});
        let heard = app.call("ft8", start);
        let missing = app.try_call("ft8", json!({"action": "answer", "number": 999_999}));
        assert!(missing.unwrap_err().contains("gone"));
        let before = app.look(|s| s.contacts.len());

        let answer = app.call("ft8", json!({"action": "call"}));
        assert_eq!(answer["sending"]["message"], "CQ DX Q0OWN KN41");
        let first = heard["heard"].as_array().unwrap();
        let first = first.iter().find(|h| h["cq"] == true).unwrap();
        // The answer takes the place of the call.
        let number = first["number"].clone();
        let answer = app.call("ft8", json!({"action": "answer", "number": number}));
        let message = answer["sending"]["message"].as_str().unwrap();
        let from = first["from"].as_str().unwrap();
        assert_eq!(message, format!("{from} Q0OWN KN41"));
        app.until("it does not end", |s| {
            s["ft8"]["sending"]["running"] == json!(false)
        });
        assert!(app.look(|s| s.last_test()).is_some(), "{device:?}");
        assert_eq!(app.look(|s| s.contacts.len()), before);

        app.call("ft8", json!({"action": "call"}));
        app.call("ft8", json!({"action": "stop_sending"}));
        assert!(!app.look(|s| s.is_ft8_sending()));
        // Nothing is sent without listening.
        app.call("ft8", json!({"action": "call"}));
        app.call("ft8", json!({"action": "stop"}));
        app.until("it goes on", |s| {
            s["ft8"]["sending"]["running"] == json!(false)
        });
    }
}

/// A call takes the turn that was chosen, and a station that was marked as the next one is answered by itself once the
/// running message is over.
#[gpui::test]
fn the_turn_is_chosen_and_the_next_station_waits(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let own = json!({"values": {"Callsign": "Q0OWN", "Grid locator": "KN41"}});
    app.call("set", own);
    app.call("show", json!({"screen": "FT8"}));
    let start = json!({"action": "start", "mode": "FT4", "frequency_hz": 14.08e6});
    let heard = app.call("ft8", start);
    for turn in ["Second", "First"] {
        app.call("set", json!({"values": {TURN: turn}}));
        let answer = app.call("ft8", json!({"action": "call"}));
        assert_eq!(answer["sending"]["turn"], turn);
        assert_eq!(answer["sending"]["then"], json!(null));
    }
    let first = heard["heard"].as_array().unwrap();
    let first = first.iter().find(|h| h["cq"] == true).unwrap();
    let (number, from) = (first["number"].clone(), first["from"].as_str().unwrap());
    // Whoever stops forgets the next one too.
    let waits = json!({"action": "answer_then", "number": number});
    let answer = app.call("ft8", waits.clone());
    assert_eq!(answer["sending"]["then"], from);
    assert_eq!(answer["sending"]["message"], "CQ Q0OWN KN41");
    let answer = app.call("ft8", json!({"action": "stop_sending"}));
    assert_eq!(answer["sending"]["then"], json!(null));
    // The call goes into a recording and ends, then the station is answered.
    app.call("ft8", json!({"action": "call"}));
    app.call("ft8", waits);
    let message = format!("{from} Q0OWN KN41");
    app.until("the next one is not answered", |s| {
        s["ft8"]["sending"]["message"] == json!(message)
    });
    assert_eq!(app.call("ft8", json!({}))["sending"]["then"], json!(null));
    app.until("it does not end", |s| {
        s["ft8"]["sending"]["running"] == json!(false)
    });
}

/// Whoever stops a message that is on its way can call again at once: the new call waits until the old one is silent.
#[gpui::test]
fn a_call_right_after_a_stop_is_taken(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let own = json!({"values": {"Callsign": "Q0OWN", "Grid locator": "KN41"}});
    app.call("set", own);
    app.call("show", json!({"screen": "FT8"}));
    let start = json!({"action": "start", "mode": "FT4", "frequency_hz": 14.08e6});
    app.call("ft8", start);
    app.call("ft8", json!({"action": "call"}));
    app.until("nothing goes out", |s| {
        s["ft8"]["sending"]["now"] == json!(true)
    });
    // In one step, so that the sender has no time to end in between.
    let result = app.look(|s| {
        s.stop_ft8();
        (s.is_testing(), s.call_ft8())
    });
    assert_eq!(result, (true, Ok(())));
    let answer = app.call("ft8", json!({}));
    assert_eq!(answer["sending"]["message"], "CQ Q0OWN KN41");
    app.call("ft8", json!({"action": "stop_sending"}));
    assert!(!app.look(|s| s.is_ft8_sending()));
}

/// A message of one's own goes out once and ends. What does not fit is refused.
#[gpui::test]
fn an_own_message_is_sent_once(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let own = json!({"values": {"Callsign": "Q0OWN", "Grid locator": "KN41"}});
    app.call("set", own);
    app.call("show", json!({"screen": "FT8"}));
    let start = json!({"action": "start", "mode": "FT4", "frequency_hz": 14.08e6});
    app.call("ft8", start);
    let long = app.try_call("ft8", json!({"text": "this is far too long for it"}));
    assert!(long.unwrap_err().contains("13 characters"));
    assert!(!app.look(|s| s.is_ft8_sending()));
    let answer = app.call("ft8", json!({"text": "tnx 73 gl"}));
    assert_eq!(answer["sending"]["message"], "TNX 73 GL");
    assert_eq!(answer["sending"]["with"], json!(null));
    assert_eq!(app.look(|s| s.text(TEXT).to_string()), "");
    let before = app.look(|s| s.contacts.len());
    app.until("it does not end", |s| {
        s["ft8"]["sending"]["running"] == json!(false)
    });
    assert!(app.look(|s| s.last_test()).is_some());
    assert_eq!(app.look(|s| s.contacts.len()), before);
    // The field and its button do the same.
    app.look(|s| {
        s.texts.insert(TEXT, "Q1ABC Q0OWN RR73".into());
        s.press_ft8_text();
    });
    let answer = app.call("ft8", json!({}));
    assert_eq!(answer["sending"]["message"], "Q1ABC Q0OWN RR73");
    app.call("ft8", json!({"action": "stop_sending"}));
}

/// A click beside the callsigns moves the own signal there.
#[gpui::test]
fn a_click_moves_the_own_tone(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.call("show", json!({"screen": "FT8"}));
    app.look(|s| s.read_ft8_at(14.074e6));
    app.wait(0.3);
    let places = app.look(|s| s.ft8.places());
    let right = places
        .iter()
        .map(|p| f32::from(p.0.right()))
        .fold(0.0, f32::max);
    let y = f32::from(places[0].0.center().y);
    let mut tones = Vec::new();
    for x in [right + 10.0, right + 30.0] {
        app.call("input", json!({"action": "click", "x": x, "y": y}));
        let state = app.state();
        tones.push(state["ft8"]["sending"]["tone_hz"].as_f64().unwrap());
    }
    assert!(tones[0] < tones[1] || tones[1] == 2_700.0, "{tones:?}");
    assert!(tones[0] > 1_500.0, "{tones:?}");
}

/// With a transceiver: it is tuned, keyed when the slot begins and let go when the message is over.
#[gpui::test]
fn sends_with_a_transceiver(cx: &mut TestAppContext) {
    let (mut app, told) = transceiver::connected(cx);
    let own = json!({"values": {"Callsign": "Q0OWN", "Grid locator": "KN41"}});
    app.call("set", own);
    app.call("show", json!({"screen": "FT8"}));
    app.call(
        "ft8",
        json!({"action": "start", "mode": "FT4", "frequency_hz": 14.08e6}),
    );
    transceiver::allow(&mut app);
    app.look(|s| s.texts.insert(SOUND, "test:radio".into()));
    let answer = app.call("ft8", json!({"action": "call"}));
    assert_eq!(answer["sending"]["on_the_air"], true, "{answer:#}");
    let keyed = |s: &Value| s["transceiver"]["transmitting"] == json!(true);
    // The app gives up when the radio does not answer in time, which can happen on a very busy computer.
    let mut said = Vec::new();
    while said.len() < 3 {
        let state = app.until("it is not keyed", |s| {
            keyed(s) || s["ft8"]["sending"]["running"] == json!(false)
        });
        if keyed(&state) {
            break;
        }
        said.push(state["message"].clone());
        app.call("ft8", json!({"action": "call"}));
    }
    assert!(said.len() < 3, "it is not keyed: {said:?}");
    // Keyed a little before the signal, which begins half a second after the slot.
    assert!(slot_now().1 < 2.5, "{:?}", slot_now());
    let state = app.state();
    let there = &state["transceiver"];
    assert_eq!(
        (&there["frequency_hz"], &there["mode"]),
        (&json!(14.08e6), &json!("USB-D"))
    );
    app.until("it is not let go", |s| !keyed(s));
    // The signal takes five seconds.
    assert!((4.5..7.4).contains(&slot_now().1), "{:?}", slot_now());
    assert!(app.look(|s| s.is_ft8_sending()));
    // Nothing goes out in the slots of the others.
    let slot = slot_now().0;
    app.until("it does not call again", keyed);
    let next = slot_now().0;
    assert!(
        next > slot && (next - slot).is_multiple_of(2),
        "{slot} {next}"
    );
    // A message that has fallen behind is ended before it reaches into another slot, and the call goes on.
    app.look(|s| s.delay_ft8());
    app.until("a late message goes on", |s| !keyed(s));
    assert!(slot_now().1 < 4.0, "{:?}", slot_now());
    assert!(app.look(|s| s.is_ft8_sending()));
    app.until("it does not call again", keyed);
    app.call("ft8", json!({"action": "stop_sending"}));
    app.until("it goes on", |s| !keyed(s));
    assert!(transceiver::has(&told, "RX"));
    assert!(app.look(|s| s.contacts.iter().all(|c| c.mode != "FT4")));

    // On another frequency than the receiver nothing is sent.
    app.call("ft8", json!({"action": "call"}));
    app.call("transceiver", json!({"frequency_hz": 14.2e6}));
    app.until("it goes on", |s| {
        s["ft8"]["sending"]["running"] == json!(false)
    });
    assert!(app.look(|s| !s.is_over()));
    // Neither outside the ham bands.
    app.call("ft8", json!({"frequency_hz": 13.0e6}));
    let refused = app.try_call("ft8", json!({"action": "call"})).unwrap_err();
    assert!(refused.contains("ham bands"), "{refused}");
}

/// A hound calls above 1000 Hz, replies on the tone of the expedition, and is done with its RR73.
#[gpui::test]
fn an_expedition_is_called_as_a_hound(cx: &mut TestAppContext) {
    use crate::ft8::send::HOUND;
    let mut app = Running::start(cx, Device::Computer);
    let own = json!({"values": {"Callsign": "Q0OWN", "Grid locator": "KN41"}});
    app.call("set", own);
    app.call("show", json!({"screen": "FT8"}));
    let start = json!({"action": "start", "mode": "FT8", "frequency_hz": 14.09e6, "tone_hz": 400});
    app.call("ft8", start);
    app.look(|s| s.toggle(HOUND));
    app.look(|s| s.hear_ft8_now(&[("CQ Q9FOX RI45", 330.0, -8.0)]));
    let heard = app.call("ft8", json!({}));
    let all = heard["heard"].as_array().unwrap();
    let fox = all.iter().find(|h| h["from"] == "Q9FOX").unwrap();
    let state = app.call("ft8", json!({"action": "answer", "number": fox["number"]}));
    let sending = &state["sending"];
    assert_eq!(sending["hound"], true);
    assert_eq!(sending["message"], "Q9FOX Q0OWN KN41");
    assert_eq!(sending["turn"], "Second");
    let own_tone = sending["tone_hz"].as_f64().unwrap();
    assert!(own_tone >= 1_000.0, "{sending}");
    // The report comes together with the goodbye for somebody else.
    app.look(|s| s.hear_ft8_now(&[("Q1ABC RR73; Q0OWN <Q9FOX> -14", 330.0, -8.0)]));
    let sending = app.call("ft8", json!({}))["sending"].clone();
    assert_eq!(sending["message"], "Q9FOX Q0OWN R-08");
    assert_eq!(sending["tone_hz"], 330.0);
    // Its RR73 ends the contact, no 73 follows, and the own tone is back.
    app.look(|s| s.hear_ft8_now(&[("Q0OWN RR73; Q2XYZ <Q9FOX> -11", 330.0, -8.0)]));
    app.until("the contact does not end", |s| {
        s["ft8"]["sending"]["running"] == json!(false)
    });
    let sending = app.call("ft8", json!({}))["sending"].clone();
    assert_eq!(sending["tone_hz"], own_tone);
}

/// In a contest the call names it, the exchange takes the place of the strength, and a number that is given counts up.
#[gpui::test]
fn a_contest_exchange_is_sent_and_heard(cx: &mut TestAppContext) {
    use crate::ft8::send::{CONTEST, GIVEN};
    let mut app = Running::start(cx, Device::Computer);
    let own = json!({"values": {"Callsign": "Q0OWN", "Grid locator": "KN41"}});
    app.call("set", own);
    app.call("show", json!({"screen": "FT8"}));
    let start = json!({"action": "start", "mode": "FT8", "frequency_hz": 14.09e6});
    app.call("ft8", start);
    // Without what is given nothing is called, and what no contest knows is refused.
    app.call("set", json!({"values": {CONTEST: "Field Day"}}));
    let error = app.try_call("ft8", json!({"action": "call"})).unwrap_err();
    assert!(error.contains("1D EMA"), "{error}");
    app.call("set", json!({"values": {GIVEN: "9Z nowhere"}}));
    let error = app.try_call("ft8", json!({"action": "call"})).unwrap_err();
    assert!(error.contains("9Z NOWHERE"), "{error}");
    app.call("set", json!({"values": {GIVEN: "1d ema"}}));
    let state = app.call("ft8", json!({"action": "call"}));
    assert_eq!(state["sending"]["message"], "CQ FD Q0OWN KN41");
    assert_eq!(state["sending"]["contest"], "Field Day");
    app.call("ft8", json!({"action": "stop_sending"}));
    // The Roundup: somebody calls, we answer, and the exchanges follow.
    app.call(
        "set",
        json!({"values": {CONTEST: "RTTY Roundup", GIVEN: "0007"}}),
    );
    app.look(|s| s.hear_ft8_now(&[("CQ RU Q5RUN FN42", 1_200.0, -6.0)]));
    let heard = app.call("ft8", json!({}));
    let all = heard["heard"].as_array().unwrap();
    let runner = all.iter().find(|h| h["from"] == "Q5RUN").unwrap();
    let state = app.call(
        "ft8",
        json!({"action": "answer", "number": runner["number"]}),
    );
    assert_eq!(state["sending"]["message"], "Q5RUN Q0OWN KN41");
    app.look(|s| s.hear_ft8_now(&[("Q0OWN Q5RUN 579 MA", 1_200.0, -6.0)]));
    let sending = app.call("ft8", json!({}))["sending"].clone();
    assert_eq!(sending["message"], "Q5RUN Q0OWN R 559 0007");
    assert_eq!(sending["contest_exchange"], "559 0007");
}
