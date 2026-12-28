// SPDX-License-Identifier: MPL-2.0

//! What becomes of the text that is read: the contact in the logbook, the list of who was heard, alarms, and the reports
//! to PSK Reporter.

use std::collections::BTreeSet;
use std::net::UdpSocket;
use std::time::{Duration, Instant};

use gpui::{Keystroke, TestAppContext};
use perfect_sdr_dsp::digital;
use serde_json::{Value, json};

use super::digital::radio;
use super::{Device, Running};
use crate::digital::alarms::{ALARMS, COUNTRIES, NEW, OWN};
use crate::digital::contact::{
    BEGAN, ENDED, EXCHANGE_HEARD, NUMBER_HEARD, NUMBER_SENT, QTH, STATE,
};
use crate::digital::history::{REPORT, SWITCH};
use crate::digital::words::Field;
use crate::digital::{BAND, MODE};
use crate::log_tools::{CONTEST, RUNS};
use crate::sounds::{self, Kind};
use crate::station::*;

const FIRST: f64 = 14.0715e6;

fn set(app: &mut Running, values: Value) {
    app.call("set", json!({ "values": values }));
}

/// The Digital screen with a made-up radio, whose band is not read.
fn quiet(cx: &mut TestAppContext, device: Device) -> Running {
    let mut app = Running::start(cx, device);
    let own = json!({"Callsign": "Q0OWN", "Grid locator": "KN41", MODE: "PSK31", BAND: false, SWITCH: false});
    set(&mut app, own);
    app.call("show", json!({"screen": "Digital"}));
    app.call(
        "receiver",
        json!({"frequency_hz": 14.07e6, "mode": "USB", "screen": "Digital"}),
    );
    app.look(|s| s.clear_digital_contact());
    app
}

/// The fields of the newest contact with this station.
fn logged(app: &mut Running, call: &str) -> Value {
    let found = app.call("contacts", json!({"search": call, "fields": true}));
    found["contacts"][0]["fields"].clone()
}

#[gpui::test]
fn stations_of_the_band_are_listed_ring_and_are_reported(cx: &mut TestAppContext) {
    let mode = digital::Mode::from_label("PSK125").unwrap();
    let address = radio(vec![
        (FIRST, digital::signal(mode, "CQ CQ CQ de Q1ABC Q1ABC k ")),
        (
            FIRST + 3e3,
            digital::signal(mode, "Q0OWN Q0OWN de Q3AAA/P Q3AAA/P loc JO62 k "),
        ),
    ]);
    let site = UdpSocket::bind("127.0.0.1:0").unwrap();
    site.set_read_timeout(Some(Duration::from_secs(60)))
        .unwrap();
    let mut app = Running::start(cx, Device::Computer);
    let server = site.local_addr().unwrap().to_string();
    app.look(|s| (s.ft8.reports.server, s.ft8.reports.wait) = (server, Duration::ZERO));
    // Nobody is told without being asked for.
    assert!(app.look(|s| s.is_on(SWITCH) && !s.is_on(REPORT) && !s.is_on(OWN)));
    set(
        &mut app,
        json!({
            "Callsign": "Q0OWN", "Grid locator": "KN41", MODE: "PSK125", BAND: true,
            REPORT: true, OWN: true, ALARMS: "-CQ, Q1*, CQ CQ",
            sounds::MESSAGE: "Beep", sounds::ALARM: "Deep",
        }),
    );
    app.call("radio", json!({"action": "connect", "radio": address}));
    app.call("show", json!({"screen": "Digital"}));
    app.call(
        "receiver",
        json!({"frequency_hz": FIRST - 1500.0, "mode": "USB", "screen": "Digital"}),
    );
    app.call("digital", json!({"on": true}));
    let limit = Instant::now() + Duration::from_secs(90);
    let history = loop {
        app.wait(0.5);
        std::thread::sleep(Duration::from_millis(100));
        let answer = app.call("digital", json!({"history": "show"}));
        let history = answer["history"].clone();
        let heard = history["heard"].as_array().unwrap();
        let is_there = |call: &str| heard.iter().any(|h| h["callsign"] == call);
        if is_there("Q1ABC") && is_there("Q3AAA/P") {
            break history;
        }
        assert!(Instant::now() < limit, "{history:#}");
    };
    let heard = history["heard"].as_array().unwrap();
    assert!(heard.iter().all(|h| h["callsign"] != "Q0OWN"), "{history}");
    let first = heard.iter().find(|h| h["callsign"] == "Q1ABC").unwrap();
    assert_eq!(
        (&first["band"], &first["mode"]),
        (&json!("20m"), &json!("PSK125"))
    );
    assert!((first["frequency_hz"].as_f64().unwrap() - FIRST).abs() < 20.0);

    // Each once, as long as it stays on its frequency.
    app.wait(1.0);
    let mut rang = app.look(|s| s.digital.rang.clone());
    rang.sort();
    assert_eq!(rang, ["CQ CQ", "Q0OWN", "Q1*"]);
    let sounds = app.look(|s| s.sounds.rung.clone());
    for sound in [(Kind::Message, "Beep"), (Kind::Alarm, "Deep")] {
        assert!(sounds.contains(&sound), "{sounds:?}");
    }

    let mut reader = crate::ft8::reports::tests::Site::default();
    let mut told = BTreeSet::new();
    let mut packet = [0; 2000];
    while told.len() < 2 {
        app.wait(0.5);
        let (length, _) = site.recv_from(&mut packet).expect("a report");
        let (receiver, heard) = reader.read(&packet[..length]);
        assert_eq!(
            (&receiver[&2][..], &receiver[&4][..]),
            (&b"Q0OWN"[..], &b"KN41"[..])
        );
        for station in heard {
            assert_eq!(station[&10], b"PSK125");
            told.insert(String::from_utf8(station[&1].clone()).unwrap());
        }
    }
    assert!(
        told.contains("Q1ABC") && told.contains("Q3AAA/P"),
        "{told:?}"
    );

    // A press on the line of a station begins a contact with it.
    app.look(|s| s.take_word(Field::Call, "q3aaa/p"));
    let answer = app.call("digital", json!({"contact": "log"}));
    assert!(answer["said"].is_string(), "{answer}");
    let entry = logged(&mut app, "Q3AAA/P");
    assert_eq!(
        (&entry["MODE"], &entry["SUBMODE"]),
        (&json!("PSK"), &json!("PSK125"))
    );
    let saved = app.call("digital", json!({"history": "save"}));
    let text = std::fs::read_to_string(saved["file"].as_str().unwrap()).unwrap();
    assert!(text.contains("Q1ABC") && text.contains("20m"), "{text}");
    // What is still being read would come back into the list.
    set(&mut app, json!({BAND: false, SWITCH: false}));
    app.call("digital", json!({"history": "clear"}));
    assert!(app.try_call("digital", json!({"history": "save"})).is_err());
}

/// The radios of the first start only make their signals up.
#[gpui::test]
fn made_up_stations_are_not_reported(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Iphone);
    let values = json!({"Callsign": "Q0OWN", "Grid locator": "KN41", BAND: true, REPORT: true});
    set(&mut app, values);
    app.call("show", json!({"screen": "Digital"}));
    app.call(
        "receiver",
        json!({"frequency_hz": 14.07e6, "mode": "USB", "screen": "Digital"}),
    );
    set(&mut app, json!({crate::digital::SWITCH: true}));
    let limit = Instant::now() + Duration::from_secs(60);
    while app.look(|s| s.digital.notes.heard().is_empty()) {
        app.wait(0.5);
        std::thread::sleep(Duration::from_millis(20));
        assert!(Instant::now() < limit, "nobody was heard");
    }
    app.wait(2.0);
    assert_eq!(
        app.look(|s| (s.ft8.reports.waiting(), s.ft8.reports.sent)),
        (0, 0)
    );
}

#[gpui::test]
fn received_words_make_a_contact(cx: &mut TestAppContext) {
    for device in [Device::Computer, Device::Iphone] {
        let mut app = quiet(cx, device);
        for (word, field) in [
            ("q1abc,", "Callsign"),
            ("ADA", "Name"),
            ("berlin", "QTH"),
            ("jo62qm.", "Locator"),
            ("579", "Report received"),
            ("tx", "State"),
            ("nice", "Remark"),
            ("antenna", "Remark"),
        ] {
            app.call("digital", json!({"take": word, "take_as": field}));
        }
        let shown = app.call("digital", json!({"take": "599"}));
        let shown = &shown["contact"];
        assert_eq!(
            (&shown["Call"], &shown["Received"], &shown["Sent"]),
            (&json!("Q1ABC"), &json!("599"), &json!("599"))
        );
        assert!(shown["station"]["way"].as_str().unwrap().ends_with('°'));
        set(&mut app, json!({BEGAN: "0005", ENDED: "00:09:30"}));
        app.call("digital", json!({"contact": "log"}));
        let entry = logged(&mut app, "Q1ABC");
        for (name, value) in [
            ("MODE", "PSK"),
            ("SUBMODE", "PSK31"),
            ("BAND", "20m"),
            ("NAME", "Ada"),
            ("QTH", "Berlin"),
            ("GRIDSQUARE", "JO62qm"),
            ("STATE", "TX"),
            ("RST_SENT", "599"),
            ("RST_RCVD", "599"),
            ("COMMENT", "nice antenna"),
            ("TIME_ON", "0005"),
            ("TIME_OFF", "000930"),
        ] {
            let is = entry[name].as_str().unwrap_or_default();
            assert!(
                is.eq_ignore_ascii_case(value),
                "{device:?} {name}: {entry:#}"
            );
        }
        assert_eq!(entry["QSO_DATE"], entry["QSO_DATE_OFF"]);
        // Everything is empty for the next one, but for the reports.
        let empty = app.look(|s| s.digital_contact_json());
        assert_eq!(empty, json!({"Sent": "599", "Received": "599"}));

        // Another callsign begins another contact.
        app.look(|s| {
            s.take_word(Field::Call, "Q1ABC");
            s.take_word(Field::Qth, "Berlin");
            s.take_word(Field::Call, "Q2XYZ");
        });
        let (qth, began) = app.look(|s| (s.text(QTH).to_string(), s.text(BEGAN).to_string()));
        assert_eq!((qth.as_str(), began.len()), ("", 5));
        app.call("digital", json!({"contact": "clear"}));
        assert_eq!(app.look(|s| s.text(BEGAN).to_string()), "");
        let error = app.try_call("digital", json!({"take": "Q1ABC", "take_as": "shoe"}));
        assert!(error.unwrap_err().contains("shoe"));
        // What is wrong stays to be corrected.
        set(&mut app, json!({"Call": "Q2XYZ", NUMBER_HEARD: "many"}));
        assert!(app.try_call("digital", json!({"contact": "log"})).is_err());
        assert_eq!(app.look(|s| s.text("Call").to_string()), "Q2XYZ");
    }
}

#[gpui::test]
fn a_contest_counts_by_itself(cx: &mut TestAppContext) {
    let mut app = quiet(cx, Device::Computer);
    set(&mut app, json!({CONTEST: "MADE-UP-RTTY", MODE: "RTTY 45"}));
    app.look(|s| s.switch_digital_contest());
    assert!(app.look(|s| s.is_on(RUNS)));
    for (call, number) in [("Q1ABC", "17"), ("Q2XYZ", "18")] {
        app.call("digital", json!({"take": call}));
        app.look(|s| s.take_word(Field::Serial, number));
        app.look(|s| s.take_word(Field::Exchange, "dx"));
        app.call("digital", json!({"contact": "log"}));
    }
    let entry = logged(&mut app, "Q2XYZ");
    assert_eq!(entry["CONTEST_ID"], "MADE-UP-RTTY");
    assert_eq!((&entry["STX"], &entry["SRX"]), (&json!("2"), &json!("18")));
    assert_eq!(
        (&entry["MODE"], &entry["SRX_STRING"]),
        (&json!("RTTY"), &json!("DX"))
    );
    // A number that was typed counts.
    set(
        &mut app,
        json!({"Call": "Q3AAA", NUMBER_SENT: "50", EXCHANGE_HEARD: ""}),
    );
    app.call("digital", json!({"contact": "log"}));
    assert_eq!(logged(&mut app, "Q3AAA")["STX"], "50");
    app.look(|s| s.switch_digital_contest());
    assert!(!app.look(|s| s.is_on(RUNS)));
}

#[gpui::test]
fn keys_go_through_the_fields_and_what_was_typed_is_not_kept(cx: &mut TestAppContext) {
    let mut app = quiet(cx, Device::Computer);
    app.look(|s| {
        s.take_word(Field::Call, "Q1ABC");
        let key = |text: &'static str| Keystroke::parse(text).unwrap();
        assert!(s.digital_contact_key("Call", &key("tab")));
        assert_eq!(s.editing, Some("Name"));
        assert!(s.digital_contact_key("Name", &key("shift-tab")));
        assert_eq!(s.editing, Some("Call"));
        assert!(!s.digital_contact_key("Call", &key("a")));
        assert!(!s.digital_contact_key("Search", &key("enter")));
        assert!(s.digital_contact_key("Call", &key("enter")));
        assert!(s.contacts.iter().any(|c| c.call == "Q1ABC"));
        // Somewhere else the keys belong to others.
        s.screen = Screen::Receive;
        assert!(!s.digital_contact_key("Call", &key("tab")));
        s.screen = Screen::Digital;

        s.texts.insert(NEW, "cq test, 3y*".into());
        s.add_text_alarm();
        s.toggle_text_alarm("3Y*");
        s.remove_text_alarm("CQ");
        assert_eq!(s.text(ALARMS), "-CQ DX, CQ TEST, -3Y*");
        assert!(s.alarm_in("pse cq test de Q1ABC") && !s.alarm_in("cq de Q1ABC"));
        s.toggle_text_alarm("CQ TEST");
        assert!(!s.alarm_in("pse cq test de Q1ABC"));
        s.take_word(Field::State, "TX");
    });
    set(
        &mut app,
        json!({REPORT: true, COUNTRIES: true, SWITCH: false}),
    );
    // The settings are written now and then.
    app.wait(3.0);
    let mut again = app.start_again(cx);
    again.look(|s| {
        assert_eq!(s.text(ALARMS), "-CQ DX, -CQ TEST, -3Y*");
        assert_eq!((s.text(STATE), s.text(BEGAN)), ("", ""));
        assert!(s.is_on(REPORT) && s.is_on(COUNTRIES) && !s.is_on(SWITCH));
    });
}
