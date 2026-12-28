// SPDX-License-Identifier: MPL-2.0

//! Several transceivers, made up inside the program and behind a port of this computer.

use gpui::TestAppContext;
use serde_json::{Value, json};

use super::transceiver::{allow, has, radio, until};
use super::{Device, Running};
use crate::config;
use crate::transceiver::garage::*;
use crate::transceiver::send::ALLOWED;
use crate::transceiver::setup::{MADE_UP, MODEL, PORT};
use crate::transceiver::{PASSWORD, SWITCH, WAY};

/// Adds a made-up radio with this name, as the active one.
fn add(app: &mut Running, name: &str, model: &str) {
    app.call("transceiver", json!({"action": "add_radio", "radio": name}));
    app.call(
        "set",
        json!({"values": {WAY: "Made-up radio", MODEL: model}}),
    );
}

/// The app with two of them, connected at the same time. "Two" is the active one.
fn two(cx: &mut TestAppContext) -> Running {
    let mut app = Running::start(cx, Device::Computer);
    for (name, model) in [("One", "Icom IC-7300"), ("Two", "Kenwood TS-590S")] {
        add(&mut app, name, model);
        app.call("transceiver", json!({"action": "connect"}));
    }
    until(&mut app, "both are connected", |s| {
        is(s, "One", "connected", true) && is(s, "Two", "connected", true)
    });
    app
}

fn of<'a>(state: &'a Value, name: &str) -> &'a Value {
    let all = state["saved_radios"].as_array().unwrap();
    all.iter().find(|r| r["name"] == name).unwrap()
}

fn is(state: &Value, name: &str, what: &str, value: impl Into<Value>) -> bool {
    of(state, name)[what] == value.into()
}

fn tune(app: &mut Running, name: &str, hz: f64) {
    app.call("transceiver", json!({"radio": name, "frequency_hz": hz}));
}

#[gpui::test]
fn the_radio_of_an_earlier_version_is_the_first_one(cx: &mut TestAppContext) {
    let app = Running::start(cx, Device::Computer);
    app.enter();
    let folder = config::folder().unwrap();
    let mut old = config::load();
    old.set.clear();
    for (name, value) in [
        (SWITCH, "true"),
        (WAY, "Made-up radio"),
        (MODEL, "Icom IC-705"),
        ("Level to the radio", "35"),
        ("Transceiver user", "Q1ABC"),
        ("Follow transceiver", "Both ways"),
    ] {
        old.set.insert(name.into(), value.into());
    }
    // Closing the app writes the file, so the old one has to come after it.
    let mut app = app.start_again(cx);
    app.wait(0.2);
    config::save(&old).unwrap();
    let accounts = json!({"transceiver_password": "very secret"}).to_string();
    std::fs::write(folder.join("accounts.json"), accounts).unwrap();
    app.look(|s| s.config.set = old.set.clone());
    app.look(|s| s.restore());
    app.look(|s| s.load_accounts());
    until(&mut app, "connected as before", |s| s["connected"] == true);
    let state = app.call("transceiver", json!({}));
    assert_eq!(state["radio"], "Icom IC-705");
    assert_eq!(state["saved_radios"].as_array().unwrap().len(), 1);
    app.look(|s| {
        assert!(s.is_on(AT_START));
        assert_eq!(s.option("Follow transceiver"), "Both ways");
        assert_eq!(s.text("Transceiver user"), "Q1ABC");
        assert_eq!(s.text(PASSWORD), "very secret");
        assert_eq!(s.value(crate::station::Slider::Radio), 35.0);
    });
    // The password is not in the settings, nor in what other programs see.
    app.look(|s| s.save());
    let text = std::fs::read_to_string(folder.join("desktop.conf")).unwrap();
    assert!(
        text.contains(SAVED) && !text.contains("very secret"),
        "{text}"
    );
    let told = app.state().to_string() + &app.call("transceiver", json!({})).to_string();
    assert!(!told.contains("very secret"));
}

#[gpui::test]
fn two_are_connected_and_keep_what_is_theirs(cx: &mut TestAppContext) {
    let mut app = two(cx);
    tune(&mut app, "One", 7.05e6);
    tune(&mut app, "Two", 21.2e6);
    until(&mut app, "each has its own", |s| {
        is(s, "One", "frequency_hz", 7.05e6)
            && is(s, "Two", "frequency_hz", 21.2e6)
            && s["frequency_hz"] == 21.2e6
    });
    // What is asked for by name is about that one, and the active one stays.
    let one = app.call("transceiver", json!({"radio": "one"}));
    assert_eq!(one["frequency_hz"], 7.05e6);
    let there = app.look(|s| s.transceiver_called("One").unwrap().status.frequency);
    assert_eq!(there, Some(7.05e6));
    let model = app.look(|s| s.with_transceiver("One", |s| s.option(MODEL)));
    assert_eq!(model, Ok("Icom IC-7300"));
    assert_eq!(app.look(|s| s.option(MODEL)), "Kenwood TS-590S");
    assert!(app.look(|s| s.with_transceiver("Three", |_| ())).is_err());
    assert!(app.look(|s| s.transceiver_called("Three").is_none()));

    let found = app.call("search", json!({"text": "Radio: One"}));
    assert!(found["functions"].to_string().contains("Radio: One"));
    app.call("search", json!({"run": "Radio: One"}));
    let state = app.call("transceiver", json!({}));
    assert_eq!(
        (&state["radio"], &state["frequency_hz"]),
        (&json!("One"), &json!(7.05e6))
    );
    assert!(is(&state, "Two", "connected", true));

    app.call(
        "transceiver",
        json!({"action": "disconnect", "radio": "Two"}),
    );
    until(&mut app, "only one is left", |s| {
        is(s, "Two", "connected", false) && is(s, "One", "connected", true)
    });
    for wrong in [
        json!({"action": "choose_radio", "radio": "Three"}),
        json!({"action": "choose_radio"}),
        json!({"action": "remove_radio"}),
        json!({"action": "add_radio", "radio": "one"}),
        json!({"radio": "Three"}),
    ] {
        let done = app.try_call("transceiver", wrong.clone());
        assert!(done.is_err(), "{wrong}");
    }
}

#[gpui::test]
fn only_the_right_one_is_keyed(cx: &mut TestAppContext) {
    let mut app = two(cx);
    // Allowed for one is not allowed for the other.
    allow(&mut app);
    app.call(
        "transceiver",
        json!({"action": "choose_radio", "radio": "One"}),
    );
    assert!(!app.look(|s| s.is_on(ALLOWED)));
    let error = app.try_call("transceiver", json!({"action": "transmit"}));
    assert!(error.unwrap_err().contains(ALLOWED));
    app.wait(1.0);
    let state = app.call("transceiver", json!({}));
    assert!(is(&state, "Two", "transmitting", false));

    // By its name the other one is keyed, and only that.
    app.call("transceiver", json!({"action": "transmit", "radio": "Two"}));
    until(&mut app, "keyed", |s| is(s, "Two", "transmitting", true));
    let state = app.call("transceiver", json!({}));
    assert!(is(&state, "One", "transmitting", false));
    // Whoever says stop means everything.
    app.call("transceiver", json!({"action": "stop"}));
    until(&mut app, "let go", |s| is(s, "Two", "transmitting", false));

    // Going to another radio ends what the one before was sending.
    app.call(
        "transceiver",
        json!({"action": "choose_radio", "radio": "Two"}),
    );
    app.call("transceiver", json!({"action": "transmit"}));
    until(&mut app, "keyed", |s| s["transmitting"] == true);
    app.call(
        "transceiver",
        json!({"action": "choose_radio", "radio": "One"}),
    );
    until(&mut app, "let go", |s| {
        is(s, "Two", "transmitting", false) && is(s, "One", "transmitting", false)
    });
}

#[gpui::test]
fn one_follows_the_other(cx: &mut TestAppContext) {
    let mut app = two(cx);
    app.call(
        "set",
        json!({"values": {ROLE: FOLLOWS_IT, SHIFT: "116000000"}}),
    );
    app.look(|s| s.with_transceiver("One", |s| s.set_option(ROLE, LEADS)))
        .unwrap();
    app.call(
        "transceiver",
        json!({"radio": "One", "frequency_hz": 28.2e6, "mode": "CW"}),
    );
    until(&mut app, "it follows", |s| {
        is(s, "Two", "frequency_hz", 144.2e6) && s["mode"] == "CW"
    });
    // Tuning the one that follows moves nobody.
    tune(&mut app, "Two", 144.3e6);
    until(&mut app, "tuned", |s| is(s, "Two", "frequency_hz", 144.3e6));
    app.wait(1.0);
    let state = app.call("transceiver", json!({}));
    assert!(is(&state, "One", "frequency_hz", 28.2e6), "{state:#}");
    // Until that is wanted.
    app.call("set", json!({"values": {BACK: true}}));
    until(&mut app, "it is taken back first", |s| {
        is(s, "Two", "frequency_hz", 144.2e6)
    });
    app.wait(0.5);
    tune(&mut app, "Two", 144.35e6);
    until(&mut app, "the other way", |s| {
        is(s, "One", "frequency_hz", 28.35e6) && is(s, "Two", "frequency_hz", 144.35e6)
    });
    // Only one leads.
    app.call("set", json!({"values": {ROLE: LEADS}}));
    app.wait(0.2);
    let state = app.call("transceiver", json!({}));
    assert!(is(&state, "One", "together", FOLLOWS_IT) && is(&state, "Two", "together", LEADS));
}

#[gpui::test]
fn they_are_there_after_a_restart(cx: &mut TestAppContext) {
    let mut app = two(cx);
    app.call(
        "set",
        json!({"values": {AT_START: true, PASSWORD: "of two"}}),
    );
    allow(&mut app);
    app.look(|s| s.with_transceiver("One", |s| s.texts.insert(PASSWORD, "of one".into())))
        .unwrap();
    app.look(|s| s.follow_sync());
    app.look(|s| s.save());
    let folder = config::folder().unwrap();
    let text = std::fs::read_to_string(folder.join("desktop.conf")).unwrap();
    assert!(!text.contains("of one") && !text.contains("of two"));

    let mut app = app.start_again(cx);
    until(&mut app, "the one that shall is connected", |s| {
        s["radio"] == "Two" && s["connected"] == true
    });
    let state = app.call("transceiver", json!({}));
    assert!(is(&state, "One", "on", false), "{state:#}");
    assert!(is(&state, "One", "model", "Icom IC-7300"));
    assert!(!app.look(|s| s.is_on(ALLOWED)));
    assert_eq!(app.look(|s| s.text(PASSWORD).to_string()), "of two");
    let one = app.look(|s| s.with_transceiver("One", |s| s.text(PASSWORD).to_string()));
    assert_eq!(one, Ok("of one".into()));

    // The first radio, which nobody has set up, and the other two are removed.
    for _ in 0..3 {
        let state = app.call("transceiver", json!({"action": "list_radios"}));
        let name = state["radios"][0]["name"].clone();
        app.call(
            "transceiver",
            json!({"action": "remove_radio", "radio": name}),
        );
    }
    let state = app.call("transceiver", json!({}));
    assert_eq!(state["saved_radios"].as_array().unwrap().len(), 1);
    assert_eq!(
        (&state["on"], &state["saved_radios"][0]["model"]),
        (&json!(false), &json!(null))
    );
}

#[gpui::test]
fn names_and_copies(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    add(&mut app, "", "Icom IC-7300");
    app.call("transceiver", json!({"action": "copy_radio"}));
    let names = app.look(|s| s.transceivers());
    assert_eq!(names[1..], ["Icom IC-7300", "Icom IC-7300 2"]);
    app.call("set", json!({"values": {NAME: "Upstairs"}}));
    assert_eq!(app.look(|s| s.transceiver_name()), "Upstairs");
}

#[gpui::test]
fn finds_the_port(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.call(
        "transceiver",
        json!({"action": "add_radio", "radio": "Mine"}),
    );
    let without = app.try_call("transceiver", json!({"action": "find_radio"}));
    assert!(without.unwrap_err().contains("model"));
    app.call(
        "set",
        json!({"values": {MODEL: "Kenwood any radio with Kenwood commands"}}),
    );
    let without = app.try_call("transceiver", json!({"action": "find_radio"}));
    assert!(without.unwrap_err().contains("port"));

    let (address, told) = radio();
    let ports = [
        ("no-such-port".to_string(), String::new()),
        (address.clone(), String::new()),
    ];
    MADE_UP.set(ports.into());
    app.call("transceiver", json!({"action": "find_radio"}));
    until(&mut app, "found", |_| has(&told, "ID"));
    let mut state = Value::Null;
    for _ in 0..400 {
        std::thread::sleep(std::time::Duration::from_millis(20));
        app.wait(0.05);
        state = app.call("transceiver", json!({"action": "list_radios"}));
        if !app.look(|s| s.is_finding()) {
            break;
        }
    }
    let words = state["finding"].as_str().unwrap();
    assert!(words.starts_with("Found: Kenwood TS-590S"), "{state:#}");
    assert_eq!(state["tried"][0]["port"], "no-such-port");
    // It only asked who is there.
    assert!(told.lock().unwrap().iter().all(|t| t == "ID"));
    assert_eq!(app.look(|s| s.option(MODEL)), "Kenwood TS-590S");
    app.call("transceiver", json!({"action": "connect"}));
    until(&mut app, "connected", |s| s["connected"] == true);

    // It can be stopped.
    let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    MADE_UP.set(vec![(
        silent.local_addr().unwrap().to_string(),
        String::new(),
    )]);
    app.look(|s| s.find_transceiver()).unwrap();
    assert!(app.look(|s| s.is_finding()));
    app.look(|s| s.stop_finding());
    app.wait(0.2);
    assert!(!app.look(|s| s.is_finding()));
    assert_eq!(app.look(|s| s.text(PORT).to_string()), "");
    MADE_UP.set(Vec::new());
}

/// The page on every device, with every way to a radio, and everything on it is pressed.
#[gpui::test]
fn the_page_can_be_pressed_anywhere(cx: &mut TestAppContext) {
    let _ = cx;
    for device in Device::ALL {
        let mut own = TestAppContext::single();
        let mut app = Running::start(&mut own, device);
        add(&mut app, "One", "Icom IC-7300");
        app.call("transceiver", json!({"action": "connect"}));
        add(&mut app, "Two", "Yaesu FT-991A");
        app.call(
            "set",
            json!({"values": {ROLE: FOLLOWS_IT, "Show info buttons": true}}),
        );
        let ways = crate::transceiver::setup::ways();
        for way in ways {
            app.call("set", json!({"values": {WAY: way}}));
            app.look(|s| s.open_connections());
            app.wait(0.1);
        }
        app.look(|s| s.texts.insert(FIND, "ft9".into()));
        app.wait(0.1);
        app.press(61, |s| {
            s.dialog = None;
            s.open_connections();
        });
        own.quit();
    }
}
