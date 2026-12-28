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
use crate::rotator_map::Kind;
use crate::rotor;
use crate::station::{Screen, now};

/// Every command that made it move.
pub type Told = Arc<Mutex<Vec<String>>>;

pub fn rotctld() -> (String, Told) {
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

pub fn last(app: &mut Running, told: &Told, count: usize) -> String {
    let limit = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while told.lock().unwrap().len() < count {
        let now = std::time::Instant::now();
        assert!(
            now < limit,
            "{count} commands: {told:?} {:#}",
            app.state()["rotator"]
        );
        std::thread::sleep(std::time::Duration::from_millis(25));
        app.wait(0.1);
    }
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

/// The direction of the last turn.
fn direction(app: &mut Running, told: &Told, count: usize) -> f64 {
    let line = last(app, told, count);
    line.split(' ').nth(1).unwrap().parse().unwrap()
}

fn is_close(a: f64, b: f64) -> bool {
    ((a - b + 180.0).rem_euclid(360.0) - 180.0).abs() < 4.0
}

#[gpui::test]
fn turns_to_callsigns_countries_and_kept_directions(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let told = connect(&mut app);
    app.wait(0.3);
    let way = app.call("rotator", json!({"action": "bearing", "to": "JA1ABC"}));
    let japan = way["short_path"]["azimuth"].as_f64().unwrap();
    assert!((30.0..70.0).contains(&japan), "{way}");
    assert!(told.lock().unwrap().is_empty(), "it only asks");
    app.call("rotator", json!({"to": "ja1abc"}));
    assert!(is_close(direction(&mut app, &told, 1), japan));
    app.call("rotator", json!({"to": "Japan", "path": "long"}));
    assert!(is_close(direction(&mut app, &told, 2), japan + 180.0));
    assert_eq!(app.state()["rotator"]["path"], "long");
    // Degrees mean what they say on both paths.
    app.call("rotator", json!({"to": "90"}));
    assert!(is_close(direction(&mut app, &told, 3), 90.0));

    let keep = json!({"action": "keep", "heading": "Repeater", "azimuth": 200});
    let state = app.call("rotator", keep);
    assert_eq!(state["kept_directions"][0]["name"], "Repeater");
    assert_eq!(told.lock().unwrap().len(), 3, "keeping turns nothing");
    app.call("rotator", json!({"to": "repeater"}));
    assert!(is_close(direction(&mut app, &told, 4), 200.0));
    let state = app.call(
        "rotator",
        json!({"action": "forget", "heading": "Repeater"}),
    );
    assert_eq!(state["kept_directions"], json!([]));
    let forget = app.try_call(
        "rotator",
        json!({"action": "forget", "heading": "Repeater"}),
    );
    assert!(forget.is_err());

    let all = app.call("rotator", json!({"action": "countries"}));
    assert!(all["countries"].as_array().unwrap().len() > 300);
    let some = app.call("rotator", json!({"action": "countries", "to": "germ"}));
    assert_eq!(some["countries"].as_array().unwrap().len(), 1, "{some}");
}

#[gpui::test]
fn several_rotators_stay_connected(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let beam = connect(&mut app);
    app.call(
        "set",
        json!({"values": {rotor::NAME: "Beam", rotor::PARKING: "10"}}),
    );
    let state = app.call("rotator", json!({"action": "add", "name": "Dish"}));
    assert_eq!(state["name"], "Dish");
    assert_eq!(state["on"], false, "it has no address yet");
    assert_eq!(app.look(|s| s.text(rotor::PARKING).to_string()), "");
    let again = app.try_call("rotator", json!({"action": "add", "name": "dish"}));
    assert!(again.unwrap_err().contains("already"));
    let dish = connect(&mut app);
    app.until("both", |s| {
        s["rotator"]["rotators"][0]["connected"] == true
            && s["rotator"]["rotators"][1]["connected"] == true
    });
    app.call("rotator", json!({"azimuth": 50}));
    assert!(is_close(direction(&mut app, &dish, 1), 50.0));
    app.call("rotator", json!({"name": "beam", "azimuth": 70}));
    assert!(is_close(direction(&mut app, &beam, 1), 70.0));
    assert_eq!(dish.lock().unwrap().len(), 1);
    assert_eq!(app.look(|s| s.text(rotor::PARKING).to_string()), "10");
    app.call("rotator", json!({"action": "stop_all"}));
    assert_eq!(last(&mut app, &dish, 2), "S");
    assert_eq!(last(&mut app, &beam, 2), "S");

    app.call("rotator", json!({"action": "move_down"}));
    let names = |s: &Value| {
        let all = s["rotator"]["rotators"].as_array().unwrap().clone();
        all.iter()
            .map(|r| r["name"].as_str().unwrap().to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&app.state()), ["Dish", "Beam"]);
    assert_eq!(app.state()["rotator"]["name"], "Beam");
    app.call("rotator", json!({"action": "delete"}));
    let state = app.state();
    assert_eq!(names(&state), ["Dish"]);
    assert_eq!(state["rotator"]["connected"], true);
    assert!(
        app.try_call("rotator", json!({"action": "delete"}))
            .is_err()
    );
}

#[gpui::test]
fn chooses_the_rotator_of_the_band(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.call("show", json!({"screen": "Receive"}));
    app.call(
        "set",
        json!({"values": {rotor::NAME: "Beam", rotor::BANDS: "20m, 15m"}}),
    );
    app.call("rotator", json!({"action": "add", "name": "Yagi"}));
    app.call(
        "set",
        json!({"values": {rotor::BANDS: "2 m 70 cm", rotor::BY_BAND: true}}),
    );
    let hz = app.look(|s| s.tuned_hz()).unwrap();
    let band = perfect_sdr_logbook::band_of(hz);
    assert_eq!(band, Some("2m"), "the made-up radio is there");
    app.wait(1.0);
    assert_eq!(app.state()["rotator"]["name"], "Yagi");
    // By hand another one can be chosen, until the band changes.
    app.call("rotator", json!({"name": "Beam"}));
    app.wait(1.0);
    assert_eq!(app.state()["rotator"]["name"], "Beam");
}

#[gpui::test]
fn other_programs_turn_it(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let told = connect(&mut app);
    // A port that is free now.
    let free = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = free.local_addr().unwrap().port();
    drop(free);
    app.call(
        "set",
        json!({"values": {rotor::HAMLIB_AT: port.to_string(), rotor::FOR_HAMLIB: true}}),
    );
    app.until("the door", |s| {
        let door = &s["rotator"]["other_programs"][rotor::FOR_HAMLIB];
        door.as_str().is_some_and(|d| d.starts_with("Open"))
    });
    let mut program = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    program.write_all(b"P 222 33\n").unwrap();
    assert_eq!(last(&mut app, &told, 1), "P 222.0 33.0");
    app.until("the turn", |s| is_at(s, 222.0, 33.0));
    program.write_all(b"p\n").unwrap();
    let mut answers = BufReader::new(program.try_clone().unwrap()).lines();
    assert_eq!(answers.next().unwrap().unwrap(), "RPRT 0");
    let azimuth: f64 = answers.next().unwrap().unwrap().parse().unwrap();
    assert!(is_close(azimuth, 222.0));
    program.write_all(b"S\n").unwrap();
    assert_eq!(last(&mut app, &told, 2), "S");
    app.call("set", json!({"values": {rotor::FOR_HAMLIB: false}}));
    app.until("the closed door", |s| {
        s["rotator"]["other_programs"][rotor::FOR_HAMLIB] == "Closed"
    });
}

#[gpui::test]
fn keeps_a_record_and_sends_what_is_typed(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let told = connect(&mut app);
    app.call("rotator", json!({"azimuth": 45, "elevation": 5}));
    last(&mut app, &told, 1);
    let log = |app: &mut Running| {
        let log = app.call("rotator", json!({"action": "log"}));
        log["newest_first"].to_string()
    };
    app.wait(0.2);
    let text = log(&mut app);
    assert!(
        text.contains("P 45.0 5.0") && text.contains("Connected"),
        "{text}"
    );
    assert!(
        !text.contains("Sent      p"),
        "without the questions: {text}"
    );
    app.call("set", json!({"values": {rotor::FULL_LOG: true}}));
    assert!(log(&mut app).contains("Sent      p"));
    app.call("rotator", json!({"action": "send", "command": "M 8 1"}));
    assert_eq!(last(&mut app, &told, 2), "M 8 1");
    app.call("rotator", json!({"action": "clear_log"}));
    assert!(!log(&mut app).contains("P 45.0"));
    let speed = app.try_call("rotator", json!({"action": "speed", "speed": 2}));
    assert!(speed.is_err(), "Hamlib has no steps");
}

fn press(app: &mut Running, keys: &'static str) {
    let key = gpui::Keystroke::parse(keys).unwrap();
    assert!(app.look(|s| s.rotator_key(&key)), "{keys}");
}

#[gpui::test]
fn the_screen_turns_it(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let told = connect(&mut app);
    app.call("show", json!({"screen": "Rotator", "window": "none"}));
    app.wait(0.3);
    app.look(|s| s.turn_antenna_to_map(&perfect_sdr_orbit::Location::from_grid("JO40").unwrap()));
    assert!(is_close(direction(&mut app, &told, 1), 310.0));
    app.look(|s| s.raise_antenna(40.0).unwrap());
    let line = last(&mut app, &told, 2);
    assert!(line.ends_with(" 40.0"), "{line}");
    press(&mut app, "alt-right");
    let after = direction(&mut app, &told, 3);
    press(&mut app, "alt-shift-left");
    assert!(is_close(direction(&mut app, &told, 4), after - 1.0));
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
        app.call(
            "rotator",
            json!({"action": "keep", "heading": "Japan", "to": "PM95"}),
        );
        app.call("rotator", json!({"action": "add", "name": "Dish"}));
        app.call(
            "set",
            json!({"values": {rotor::TURN: "JA1ABC", rotor::NIGHT_ON_MAP: true}}),
        );
        app.call("show", json!({"screen": "Rotator", "window": "none"}));
        for (view, _) in rotor::View::ALL {
            for kind in [Kind::World, Kind::GreatCircle] {
                app.look(|s| {
                    s.looks.view = view;
                    s.looks.map.set_kind(kind);
                });
                app.wait(0.1);
            }
        }
        app.call("show", json!({"window": "settings", "page": rotor::PAGE}));
        app.wait(0.05);
        app.call("rotator", json!({"action": "delete"}));
        app.until("the first one", |s| s["rotator"]["connected"] == true);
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
