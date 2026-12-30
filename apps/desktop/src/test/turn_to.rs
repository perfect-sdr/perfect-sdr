// SPDX-License-Identifier: MPL-2.0

//! The antenna is turned wherever a station is seen, with the made-up rotctld of the rotator.

use gpui::TestAppContext;
use serde_json::json;

use super::rotator::{Told, connect};
use super::{Device, Node, Running};
use crate::cluster::deeds::Deed;
use crate::digital::parts::Page;
use crate::station::Screen;
use crate::tablet::quick_log::LINE;

/// Frankfurt and Japan from Istanbul, in degrees.
const FRANKFURT: f64 = 309.0;
const JAPAN: std::ops::Range<f64> = 40.0..70.0;

/// Presses a button like somebody who uses the keyboard, and gives back the direction that the rotator is told.
#[track_caller]
fn press(app: &mut Running, told: &Told, name: &str) -> f64 {
    app.listen();
    let before = told.lock().unwrap().len();
    let mut passed = Vec::new();
    for _ in 0..500 {
        app.cx.simulate_keystrokes("tab");
        app.wait(0.025);
        passed.extend(
            app.heard()
                .into_iter()
                .filter(|n| n.focused)
                .map(|n| n.name),
        );
        let is_it = |n: &Node| n.focused && n.name == name;
        if app.heard().iter().any(is_it) {
            app.cx.simulate_keystrokes("enter");
            app.cx.simulate_event(gpui::KeyUpEvent {
                keystroke: gpui::Keystroke::parse("enter").unwrap(),
            });
            return aim(app, told, before + 1);
        }
    }
    passed.truncate(80);
    panic!("{name} is not there: {:?}, {passed:?}", buttons(app));
}

/// The direction of the last command, once there are so many.
#[track_caller]
fn aim(app: &mut Running, told: &Told, count: usize) -> f64 {
    let notes = told.clone();
    app.until("a command", |_| notes.lock().unwrap().len() >= count);
    let line = told.lock().unwrap().last().unwrap().clone();
    line.split(' ').nth(1).unwrap().parse().unwrap()
}

/// The names of all buttons that turn the antenna.
fn buttons(app: &mut Running) -> Vec<String> {
    app.listen();
    let all = app.heard().into_iter().filter(|n| n.role == "Button");
    all.map(|n| n.name)
        .filter(|n| n.starts_with("Turn the antenna"))
        .collect()
}

/// Whether this text is on the screen.
fn says(app: &mut Running, text: &str) -> bool {
    app.listen();
    let all = app.heard();
    all.iter()
        .any(|n| n.name.contains(text) || n.value.contains(text))
}

fn is_near(azimuth: f64, wanted: f64) -> bool {
    (azimuth - wanted).abs() < 1.5
}

#[gpui::test]
fn from_the_line_of_a_new_contact(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = Running::start(cx, device);
        app.call("set", json!({"values": {"Grid locator": "KN41"}}));
        app.call("show", json!({"screen": "Logbook"}));
        let typed = |app: &mut Running| match app.look(|s| s.tablet.on) {
            true => app.look(|s| _ = s.texts.insert(LINE, "Q1ABC 57 59 Maria JO40 ".into())),
            false => app.look(|s| {
                s.write_contact();
                s.texts.insert("Call", "Q1ABC".into());
                s.texts.insert("Grid", "JO40".into());
                s.editing = None;
            }),
        };
        typed(&mut app);
        app.wait(0.1);
        assert!(buttons(&mut app).is_empty(), "{device:?} has no rotator");
        let told = connect(&mut app);
        typed(&mut app);
        app.wait(0.1);
        let short = press(&mut app, &told, "Turn the antenna to Q1ABC");
        assert!(is_near(short, FRANKFURT), "{device:?}: {short}");
        let long = press(&mut app, &told, "Turn the antenna the long way to Q1ABC");
        assert!(is_near(long, FRANKFURT - 180.0), "{device:?}: {long}");
        assert_eq!(
            app.state()["message"],
            "The antenna turns the long way to Q1ABC"
        );
    }
}

/// On a computer the line is beside the waterfall too, and all fields have the buttons.
#[gpui::test]
fn from_the_listen_screen_and_the_form(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let told = connect(&mut app);
    app.call("show", json!({"screen": "Receive"}));
    app.look(|s| s.texts.insert(LINE, "JA1ABC ".into()));
    app.wait(0.1);
    // Nobody said where, so it is the middle of the country.
    let there = press(&mut app, &told, "Turn the antenna to JA1ABC");
    assert!(JAPAN.contains(&there), "{there}");
    app.call("show", json!({"screen": "Logbook"}));
    app.look(|s| s.quick_to_form());
    app.wait(0.1);
    let there = press(&mut app, &told, "Turn the antenna to JA1ABC");
    assert!(JAPAN.contains(&there), "{there}");
}

#[gpui::test]
fn from_a_contact_in_the_logbook(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = Running::start(cx, device);
        let told = connect(&mut app);
        app.call("log_contact", json!({"call": "Q1ABC", "grid": "JO40"}));
        app.call("show", json!({"screen": "Logbook"}));
        app.look(|s| {
            s.texts.insert(LINE, String::new());
            if !s.tablet.on {
                s.open_contact(0);
            }
        });
        app.wait(0.1);
        let short = press(&mut app, &told, "Turn the antenna to Q1ABC");
        assert!(is_near(short, FRANKFURT), "{device:?}: {short}");
        let long = press(&mut app, &told, "Turn the antenna the long way to Q1ABC");
        assert!(is_near(long, FRANKFURT - 180.0), "{device:?}: {long}");
    }
}

#[gpui::test]
fn from_the_lookup(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = Running::start(cx, device);
        let told = connect(&mut app);
        app.call("show", json!({"screen": "Awards"}));
        app.look(|s| {
            s.look_up("JA1ABC").unwrap();
            if s.phone.on {
                s.show_person();
            }
        });
        app.wait(0.1);
        let short = press(&mut app, &told, "Turn the antenna to JA1ABC");
        assert!(JAPAN.contains(&short), "{device:?}: {short}");
        let long = press(&mut app, &told, "Turn the antenna the long way to JA1ABC");
        assert!(is_near(long, short + 180.0), "{device:?}: {long}");
    }
}

#[gpui::test]
fn from_the_ft8_screen(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = Running::start(cx, device);
        app.call(
            "set",
            json!({"values": {"Callsign": "Q0OWN", "Grid locator": "KN41"}}),
        );
        app.call("show", json!({"screen": "FT8"}));
        app.wait(0.3);
        let start = json!({"action": "start", "mode": "FT8", "frequency_hz": 14.074e6});
        let heard = app.call("ft8", start);
        let heard = heard["heard"].as_array().unwrap();
        let known = heard
            .iter()
            .find(|h| h["cq"] == true && h["grid"].is_string());
        let known = known.expect("somebody who calls");
        let (id, call) = (known["number"].as_u64().unwrap(), known["from"].as_str());
        let call = call.unwrap().to_string();
        let words = app.look(|s| {
            s.choose_heard(id);
            // A phone has the station on a page of its own.
            s.digital.page = Page::Talk;
            let (call, grid) = s.ft8_partners().remove(0);
            s.station_way_words(&call, &grid).unwrap()
        });
        app.wait(0.1);
        // The direction is there for those who turn the antenna by hand.
        assert!(says(&mut app, &words), "{device:?}: {words}");
        assert!(buttons(&mut app).is_empty(), "{device:?} has no rotator");
        let told = connect(&mut app);
        app.look(|s| {
            if s.ft8_chosen().is_none_or(|h| h.id != id) {
                s.choose_heard(id);
            }
        });
        app.wait(0.1);
        let short = press(&mut app, &told, &format!("Turn the antenna to {call}"));
        let wanted: f64 = words.split('°').next().unwrap().parse().unwrap();
        assert!(is_near(short, wanted), "{device:?}: {short}, {words}");
    }
}

/// Whoever is worked stays in sight when another message is chosen.
#[gpui::test]
fn the_ft8_screen_has_who_is_worked(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let own = json!({"values": {"Callsign": "Q0OWN", "Grid locator": "KN41"}});
    app.call("set", own);
    app.call("show", json!({"screen": "FT8"}));
    let start = json!({"action": "start", "mode": "FT8", "frequency_hz": 14.074e6});
    let heard = app.call("ft8", start);
    let heard = heard["heard"].as_array().unwrap();
    let mut calling = heard.iter().filter(|h| h["cq"] == true);
    let first = calling.next().unwrap().clone();
    let second = calling.find(|h| h["from"] != first["from"]).unwrap();
    app.call(
        "ft8",
        json!({"action": "answer", "number": first["number"]}),
    );
    let id = second["number"].as_u64().unwrap();
    let partners = app.look(|s| {
        s.choose_heard(id);
        s.ft8_partners()
    });
    let calls: Vec<_> = partners.iter().map(|p| p.0.as_str()).collect();
    assert_eq!(
        calls,
        [
            first["from"].as_str().unwrap(),
            second["from"].as_str().unwrap()
        ]
    );
}

#[gpui::test]
fn from_the_digital_modes(cx: &mut TestAppContext) {
    for device in [Device::Computer, Device::Iphone] {
        let mut app = super::digital::connected(cx, device);
        app.call("set", json!({"values": {"Grid locator": "KN41"}}));
        app.call("show", json!({"screen": "Receive"}));
        app.call("receiver", json!({"frequency_hz": 144.9e6, "mode": "USB"}));
        app.call("digital", json!({"on": true, "mode": "PSK125"}));
        let typed = |app: &mut Running| {
            app.look(|s| {
                let field = if s.tablet.on { LINE } else { "Call" };
                s.texts.insert(field, "JA1ABC".into());
            });
            app.wait(0.1);
        };
        typed(&mut app);
        let words = app.look(|s| s.station_way_words("JA1ABC", "").unwrap());
        assert!(words.starts_with("About "), "{words}");
        assert!(says(&mut app, &words), "{device:?}: {words}");
        let told = connect(&mut app);
        typed(&mut app);
        let there = press(&mut app, &told, "Turn the antenna to JA1ABC");
        assert!(JAPAN.contains(&there), "{device:?}: {there}");
    }
}

#[gpui::test]
fn from_a_station_that_sends_aprs(cx: &mut TestAppContext) {
    for device in [Device::Computer, Device::Iphone] {
        let mut app = super::digital::connected(cx, device);
        let told = connect(&mut app);
        app.call("digital", json!({"aprs": true}));
        super::digital::read(&mut app, |r| !r["packets"].as_array().unwrap().is_empty());
        app.wait(0.1);
        // 49.5 degrees north and 10 degrees east, from Istanbul.
        let there = press(&mut app, &told, "Turn the antenna to Q1ABC-9");
        assert!((305.0..315.0).contains(&there), "{device:?}: {there}");
    }
}

#[gpui::test]
fn from_the_list_of_spots(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = Running::start(cx, device);
        let told = connect(&mut app);
        app.call("show", json!({"screen": "DX spots"}));
        app.look(|s| add(s, &spot("14025.0  JA0XYZ")));
        // The button is beside the chosen station.
        app.look(|s| s.choose_spot(&spot("14025.0  JA0XYZ")));
        app.wait(0.2);
        // On a phone it is in the menu of the spot.
        if matches!(device, Device::Iphone | Device::IphoneOnItsSide) {
            let deeds = app.look(|s| s.spot_deeds(&spot("14025.0  JA0XYZ")));
            assert!(deeds.contains(&Deed::Turn), "{device:?}");
            continue;
        }
        let short = press(&mut app, &told, "Turn the antenna to JA0XYZ");
        assert!(JAPAN.contains(&short), "{device:?}: {short}");
    }
}

fn spot(text: &str) -> perfect_sdr_cluster::Spot {
    let line = format!("DX de Q2XYZ:     {text}         CW");
    perfect_sdr_cluster::read_line(&line, crate::station::now()).unwrap()
}

/// As if the cluster had sent it.
fn add(station: &mut crate::station::Station, spot: &perfect_sdr_cluster::Spot) {
    station.cluster.spots.add(spot.clone(), spot.time);
}

/// The button of the rotator is on the screens where stations are seen.
#[gpui::test]
fn the_rotator_is_in_the_head_of_other_screens(cx: &mut TestAppContext) {
    for device in [Device::Computer, Device::Ipad, Device::IpadUpright] {
        let mut app = Running::start(cx, device);
        let there = |app: &mut Running| {
            app.listen();
            let all = app.heard();
            all.iter()
                .any(|n| n.role == "Button" && n.name.starts_with("Antenna 100°"))
        };
        connect(&mut app);
        // The logbook keeps its head for the contacts; the antenna is beside the waterfall.
        for screen in ["DX spots"] {
            app.call("show", json!({"screen": screen, "window": "none"}));
            app.wait(0.1);
            assert!(there(&mut app), "{device:?}, {screen}");
            app.look(|s| s.tablet.open(crate::tablet::Sheet::Rotator));
            app.wait(0.1);
            assert!(says(&mut app, "Antenna rotator"), "{device:?}, {screen}");
            app.look(|s| s.tablet.sheet = None);
        }
    }
}

/// With everything at once, in every language.
#[gpui::test]
fn is_drawn_on_every_device(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = Running::start(cx, device);
        connect(&mut app);
        app.call("log_contact", json!({"call": "Q1ABC", "grid": "JO40"}));
        for language in ["Deutsch", "Türkçe", "English"] {
            app.call("set", json!({"values": {"Language": language}}));
            app.look(|s| {
                add(s, &spot("14025.0  JA0XYZ"));
                // The same station in the line and as the chosen contact.
                s.texts.insert(LINE, "Q1ABC ".into());
                s.look_up("Q1ABC").unwrap();
            });
            app.listen();
            for screen in Screen::ALL {
                app.call("show", json!({"screen": screen.label(), "window": "none"}));
                app.wait(0.05);
                assert!(app.unnamed().is_empty());
            }
        }
    }
}
