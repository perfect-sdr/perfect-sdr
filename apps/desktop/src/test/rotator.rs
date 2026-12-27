// SPDX-License-Identifier: MPL-2.0

//! The antenna rotator in the app, with a made-up rotctld that turns at once.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use gpui::TestAppContext;
use serde_json::{Value, json};

use super::{Device, Running};
use crate::dialogs::PAGES;
use crate::orbit::SATELLITES;
use crate::rotor;
use crate::station::{Screen, now};

/// Every command that made it move.
pub type Told = Arc<Mutex<Vec<String>>>;

fn rotctld() -> (String, Told) {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = server.local_addr().unwrap().to_string();
    let told = Told::default();
    let notes = told.clone();
    std::thread::spawn(move || {
        let mut place = (100.0, 10.0);
        for stream in server.incoming() {
            let mut stream = stream.unwrap();
            for line in BufReader::new(stream.try_clone().unwrap()).lines() {
                let Ok(line) = line else { break };
                let answer = match line.split(' ').collect::<Vec<_>>().as_slice() {
                    ["p"] => format!("{}\n{}\n", place.0, place.1),
                    words => {
                        notes.lock().unwrap().push(line.clone());
                        if let ["P", a, e] = words {
                            place = (a.parse().unwrap(), e.parse().unwrap());
                        }
                        "RPRT 0\n".into()
                    }
                };
                if stream.write_all(answer.as_bytes()).is_err() {
                    break;
                }
            }
        }
    });
    (address, told)
}

pub fn connect(app: &mut Running) -> Told {
    let (address, told) = rotctld();
    let values = json!({
        "Grid locator": "KN41", "Rotator type": "Hamlib", "Rotator address": address,
        "Rotator highest elevation": "180",
    });
    app.call("set", json!({"values": values}));
    app.call("rotator", json!({"action": "connect"}));
    app.until("the rotator", |s| {
        s["rotator"]["position"]["azimuth"] == 100.0
    });
    assert_eq!(told.lock().unwrap().len(), 0, "connecting moves nothing");
    told
}

fn last(app: &mut Running, told: &Told, count: usize) -> String {
    let notes = told.clone();
    app.until("a command", |_| notes.lock().unwrap().len() >= count);
    told.lock().unwrap().last().unwrap().clone()
}

fn is_at(state: &Value, azimuth: f64, elevation: f64) -> bool {
    let place = &state["rotator"]["position"];
    let near = |v: &Value, wanted: f64| v.as_f64().is_some_and(|v| (v - wanted).abs() < 0.2);
    near(&place["azimuth"], azimuth) && near(&place["elevation"], elevation)
}

#[gpui::test]
fn turns_the_antenna_by_hand(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let not_there = app.try_call("rotator", json!({"azimuth": 10}));
    assert!(not_there.unwrap_err().contains("not connected"));
    let told = connect(&mut app);

    app.call("rotator", json!({"azimuth": 245, "elevation": 30}));
    assert_eq!(last(&mut app, &told, 1), "P 245.0 30.0");
    app.until("the turn", |s| is_at(s, 245.0, 30.0));
    app.call("rotator", json!({"action": "long_path"}));
    assert_eq!(last(&mut app, &told, 2), "P 65.0 30.0");
    app.until("the turn", |s| is_at(s, 65.0, 30.0));
    // Frankfurt from Istanbul.
    app.call("rotator", json!({"grid": "JO40"}));
    let west = last(&mut app, &told, 3);
    assert!(
        west.starts_with("P 309") && west.ends_with(" 30.0"),
        "{west}"
    );

    // The logbook knows where the other station is.
    app.call("log_contact", json!({"call": "sv0aa", "grid": "KM17"}));
    app.call("rotator", json!({"action": "contact"}));
    let south = last(&mut app, &told, 4);
    assert!(south.starts_with("P 2"), "{south}");

    app.call("set", json!({"values": {"Rotator parking place": "180 0"}}));
    app.call("rotator", json!({"action": "park"}));
    assert_eq!(last(&mut app, &told, 5), "P 180.0 0.0");
    app.call("rotator", json!({"action": "stop"}));
    assert_eq!(last(&mut app, &told, 6), "S");
    app.call("set", json!({"values": {"Rotator parking place": ""}}));
    app.call("rotator", json!({"action": "park"}));
    assert_eq!(last(&mut app, &told, 7), "K");

    for wrong in [
        json!({"azimuth": 10, "grid": "JO40"}),
        json!({"elevation": 10}),
        json!({"azimuth": 10, "elevation": -20}),
        json!({"azimuth": 5000}),
        json!({"grid": "nowhere"}),
        json!({"action": "dance"}),
    ] {
        assert!(app.try_call("rotator", wrong.clone()).is_err(), "{wrong}");
    }
    assert_eq!(told.lock().unwrap().len(), 7);
}

#[gpui::test]
fn the_buttons_and_the_field_turn_it(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let told = connect(&mut app);
    for (i, (name, wanted)) in [
        ("Turn right", "P 110.0 10.0"),
        ("Raise antenna", "P 110.0 15.0"),
        ("Turn left", "P 100.0 15.0"),
        ("Stop the rotator", "S"),
    ]
    .into_iter()
    .enumerate()
    {
        app.call("search", json!({"run": name}));
        assert_eq!(last(&mut app, &told, i + 1), wanted);
        app.wait(0.1);
    }
    app.call("set", json!({"values": {rotor::TURN: "200 20"}}));
    app.look(|s| s.turn_antenna_as_typed());
    assert_eq!(last(&mut app, &told, 5), "P 200.0 20.0");
    assert_eq!(app.look(|s| s.text(rotor::TURN).to_string()), "");
    app.call("set", json!({"values": {rotor::TURN: "somewhere"}}));
    app.look(|s| s.turn_antenna_as_typed());
    assert!(
        app.state()["message"]
            .as_str()
            .unwrap()
            .contains("Type a direction")
    );
}

/// With another clock, because the next pass may be hours away.
#[gpui::test]
fn follows_a_satellite_through_its_pass(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let told = connect(&mut app);
    app.call(
        "set",
        json!({"values": {"Park after a pass": true, "Rotator parking place": "180 0"}}),
    );
    let iss = SATELLITES.iter().position(|s| s.name == "ISS").unwrap();
    app.look(|s| s.track(iss));
    app.call("rotator", json!({"action": "follow"}));
    app.until("the passes", |s| s["passes"][1].is_object());
    // Not the first one, which may be running.
    let pass = app.look(|s| {
        let first = s.sky.passes(now()).find(|p| p.satellite == iss).unwrap();
        *s.sky
            .passes(first.set + 1.0)
            .find(|p| p.satellite == iss)
            .unwrap()
    });
    app.look(|s| s.antenna.clock = Some(pass.rise - 1000.0));
    app.wait(0.5);
    std::thread::sleep(std::time::Duration::from_millis(200));
    told.lock().unwrap().clear();
    let count = |told: &Told| told.lock().unwrap().len();
    let at = |app: &mut Running, time: f64| {
        app.look(|s| {
            s.antenna.clock = Some(time);
            s.follow_with_antenna(time);
        });
        // The thread that talks to the rotator needs a moment.
        std::thread::sleep(std::time::Duration::from_millis(200));
        app.wait(0.05);
        let view = app.look(|s| s.sky.view(iss, time + 1.5)).unwrap();
        (view.azimuth, view.elevation.max(0.0))
    };
    // Long before nothing moves, then it waits at the place of the rise.
    at(&mut app, pass.rise - 1000.0);
    assert_eq!(count(&told), 0);
    at(&mut app, pass.rise - 100.0);
    assert_eq!(count(&told), 1);
    at(&mut app, pass.rise - 50.0);
    assert_eq!(count(&told), 1, "it is there already");
    let mut time = pass.rise + 1.0;
    while time < pass.set {
        let wanted = at(&mut app, time);
        let line = told.lock().unwrap().last().unwrap().clone();
        let mut words = line.split(' ').skip(1).map(|w| w.parse::<f64>().unwrap());
        let (azimuth, elevation) = (words.next().unwrap(), words.next().unwrap());
        // Where the antenna looks, which may be backwards.
        let (azimuth, elevation) = match elevation > 90.0 {
            true => (azimuth + 180.0, 180.0 - elevation),
            false => (azimuth, elevation),
        };
        let beside = (azimuth - wanted.0 + 180.0).rem_euclid(360.0) - 180.0;
        let beside = beside * wanted.1.to_radians().cos();
        assert!(beside.abs() < 6.0, "{line} instead of {wanted:?}");
        assert!(
            (elevation - wanted.1).abs() < 6.0,
            "{line} instead of {wanted:?}"
        );
        time += 20.0;
    }
    assert!(count(&told) > 5);
    let state = app.state();
    assert_eq!(state["rotator"]["pass"]["satellite"], "ISS");
    let before = count(&told);
    at(&mut app, pass.set + 5.0);
    // The south, because the north is both at 0 and at 360 degrees and it takes the closer one.
    assert_eq!(last(&mut app, &told, before + 1), "P 180.0 0.0");
}

#[gpui::test]
fn following_ends_when_somebody_turns_it(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let told = connect(&mut app);
    // This one stands still in the sky.
    app.call("satellite", json!({"satellite": "QO-100"}));
    app.call("rotator", json!({"action": "follow"}));
    let line = last(&mut app, &told, 1);
    let first: f64 = line.split(' ').nth(1).unwrap().parse().unwrap();
    assert!((180.0..200.0).contains(&first), "{line}");
    let state = app.state();
    assert_eq!(state["rotator"]["follows"], "QO-100");
    assert_eq!(state["rotator"]["status"], "Points to QO-100");
    app.wait(1.0);
    assert_eq!(told.lock().unwrap().len(), 1, "it is there already");
    app.call("rotator", json!({"azimuth": 20}));
    let state = app.state();
    assert_eq!(state["rotator"]["follows"], Value::Null);
    app.wait(1.0);
    assert!(last(&mut app, &told, 2).starts_with("P 20.0"));

    app.call("rotator", json!({"action": "follow"}));
    last(&mut app, &told, 3);
    app.call("rotator", json!({"action": "stop"}));
    assert_eq!(app.state()["rotator"]["follows"], Value::Null);
}

#[gpui::test]
fn says_what_is_wrong_with_the_settings(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let told = connect(&mut app);
    for (name, value, says) in [
        (rotor::LEFT, "north", "is no number"),
        (rotor::LEFT, "400", "right end"),
        (rotor::HIGHEST, "270", "up to 180"),
    ] {
        app.call("set", json!({"values": {name: value}}));
        app.wait(0.1);
        let state = app.state();
        let status = state["rotator"]["status"].as_str().unwrap().to_string();
        assert!(status.contains(says), "{status}");
        assert_eq!(state["rotator"]["connected"], false);
        assert!(app.try_call("rotator", json!({"azimuth": 10})).is_err());
        app.call("set", json!({"values": {name: ""}}));
    }
    app.until("the rotator", |s| s["rotator"]["connected"] == true);
    app.call("rotator", json!({"action": "disconnect"}));
    app.wait(0.1);
    assert_eq!(app.state()["rotator"]["status"], "Not connected");
    assert!(told.lock().unwrap().is_empty());
}

#[gpui::test]
fn is_drawn_on_every_device(cx: &mut TestAppContext) {
    assert!(PAGES.contains(&rotor::PAGE));
    for device in Device::ALL {
        let mut app = Running::start(cx, device);
        connect(&mut app);
        for way in rotor::TYPES {
            app.call("show", json!({"window": "settings", "page": rotor::PAGE}));
            app.look(|s| {
                // Only looked at, not connected.
                s.options.insert(rotor::TYPE, way);
                s.on.remove(rotor::SWITCH);
            });
            app.wait(0.05);
        }
        app.look(|s| {
            s.options.insert(rotor::TYPE, "Hamlib");
            s.on.insert(rotor::SWITCH);
        });
        app.until("the rotator", |s| s["rotator"]["connected"] == true);
        for (screen, axes) in [
            (Screen::Satellites, rotor::AXES_ALL[0]),
            (Screen::Receive, rotor::AXES_ALL[1]),
        ] {
            app.call("set", json!({"values": {rotor::AXES: axes}}));
            app.call("show", json!({"screen": screen.label(), "window": "none"}));
            app.look(|s| s.tablet.open(crate::tablet::Sheet::Rotator));
            app.wait(0.1);
        }
    }
}
