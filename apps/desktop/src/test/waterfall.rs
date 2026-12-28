// SPDX-License-Identifier: MPL-2.0

//! How the waterfall is drawn, the frequencies behind a transverter, and the sounds of the app.

use gpui::TestAppContext;
use serde_json::json;

use super::{Device, Running};
use crate::scope::ramps;
use crate::sounds::{self, Kind};
use crate::station::{Mode, Station};
use crate::waterfall as names;

/// Where the radio is really listening.
fn at_radio(app: &mut Running) -> f64 {
    app.look(|s| s.receiver().unwrap().frequency)
}

#[gpui::test]
fn a_transverter_moves_every_frequency(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.call(
        "set",
        json!({"values": {names::TRANSVERTER: "116", names::SHIFT: "-500"}}),
    );
    let lift = 116e6 - 500.0;
    app.call("receiver", json!({"frequency_hz": 144.3e6, "mode": "USB"}));
    assert_eq!(at_radio(&mut app), 144.3e6 - lift);
    let state = app.state();
    let receivers = state["receivers"].as_array().unwrap();
    let shown = |r: &&serde_json::Value| r["frequency_hz"] == json!(144.3e6);
    assert!(receivers.iter().any(|r| shown(&r)), "{receivers:#?}");
    // What is saved is the frequency on the air, and leads back to the same place.
    app.call("memory", json!({"action": "add", "name": "Beacon"}));
    let state = app.state();
    let kept = &state["memories"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["name"] == "Beacon")
        .unwrap()
        .clone();
    assert_eq!(kept["frequency_hz"], json!(144.3e6), "{kept:#}");
    app.call("receiver", json!({"frequency_hz": 145.0e6}));
    app.call("memory", json!({"action": "tune", "id": kept["id"]}));
    assert_eq!(at_radio(&mut app), 144.3e6 - lift);
    // Without it the receiver stays, and has the frequency of the radio.
    app.call(
        "set",
        json!({"values": {names::TRANSVERTER: "", names::SHIFT: ""}}),
    );
    assert_eq!(at_radio(&mut app), 144.3e6 - lift);
    for (name, wrong) in [
        (names::SHIFT, "10000"),
        (names::SHIFT, "much"),
        (names::TRANSVERTER, "x"),
        (names::OWN, "0 #000000"),
    ] {
        let refused = app.try_call("set", json!({"values": {name: wrong}}));
        assert!(refused.is_err(), "{name} {wrong}");
    }
}

#[gpui::test]
fn the_look_of_the_waterfall_is_kept(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let own = "0 #000000, 20 #101030, 40 #3050a0, 60 #30c0a0, 80 #f0e060, 100 #ffffff";
    app.call(
        "set",
        json!({"values": {names::SPEED: "Fast", names::SCALE: "Square root", names::OVER_TIME: "Low",
            names::OVER_BAND: "High", names::CUT: 20, names::GAIN: 60, names::WIDTH: 0, names::WAVE: true,
            names::GRID: false, names::SIZE: "Large", names::BOLD: true, names::OWN: own, names::NAME: "Evening"}}),
    );
    app.call("show", json!({"save_layout": "Mine"}));
    app.look(Station::save_colors_named);
    app.call("set", json!({"values": {"Colors": "Evening"}}));
    app.wait(1.0);
    let old = app.state();
    let treat = app.look(|s| s.treat());
    assert_eq!(
        (treat.width, treat.gain, treat.rows, treat.values),
        (100.0, 0.6, 2, 9)
    );
    let speed = app.look(|s| s.row_time());
    assert!(app.look(|s| {
        s.radios
            .iter()
            .all(|r| r.scope.borrow().row_time() == speed)
    }));
    app.look(|s| s.save());
    let mut app = app.start_again(cx);
    app.wait(0.5);
    let new = app.state();
    for name in [names::SPEED, names::SCALE, names::SIZE, "Colors"] {
        assert_eq!(
            old["options"][name]["value"], new["options"][name]["value"],
            "{name}"
        );
    }
    assert_eq!(new["options"]["Colors"]["value"], "Evening");
    assert_eq!(new["switches"][names::GRID], false);
    assert_eq!(new["sliders"][names::GAIN], old["sliders"][names::GAIN]);
    assert_eq!(app.look(|s| s.treat()), treat);
    assert_eq!(
        ramps::read_own(new["texts"][names::OWN].as_str().unwrap())
            .unwrap()
            .len(),
        6
    );
    // The layout knows whether there is a grid.
    app.call(
        "set",
        json!({"values": {names::GRID: true, names::WAVE: false}}),
    );
    app.call("show", json!({"layout": "Mine"}));
    assert!(app.look(|s| !s.is_on(names::GRID) && s.is_on(names::WAVE)));
}

/// It fits the height, and stays when somebody only looks.
#[gpui::test]
fn the_speed_can_be_found_by_itself(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.call("set", json!({"values": {names::SPEED: names::ITSELF}}));
    app.wait(3.0);
    let first = app.look(|s| s.row_time());
    app.wait(3.0);
    assert_eq!(app.look(|s| s.row_time()), first);
    let radio = app.look(|s| s.radios[0].scope.borrow().row_time());
    assert_eq!(radio, first);
}

/// Everything is drawn in every way without a problem, on every device.
#[gpui::test]
fn every_way_to_draw_works(cx: &mut TestAppContext) {
    for device in [Device::Computer, Device::Ipad, Device::Iphone] {
        let mut app = Running::start(cx, device);
        for screen in ["Receive", "Digital", "FT8", "SSTV"] {
            app.call("show", json!({"screen": screen}));
            for values in [
                json!({names::SCALE: "Square root", names::CUT: 50, names::WAVE: true, names::SIZE: "Very large"}),
                json!({names::GAIN: 100, names::OVER_TIME: "High", names::OVER_BAND: "High", names::ITALIC: true,
                    names::FONT: "Saira", names::COLOR: "Yellow", names::GROUND: "Dark blue"}),
                json!({names::SCALE: "Logarithmic", names::CUT: 0, names::GAIN: 0, names::OVER_TIME: "Off",
                    names::WAVE: false, names::SIZE: "Small"}),
            ] {
                app.call("set", json!({"values": values}));
                app.wait(0.2);
            }
        }
    }
}

#[gpui::test]
fn rings_only_for_what_was_chosen(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.look(|s| s.ring_for(Kind::Alarm));
    assert!(app.look(|s| s.sounds.rung.is_empty()));
    app.call(
        "set",
        json!({"values": {sounds::ALARM: "Two notes", sounds::OVER: "Beep"}}),
    );
    app.look(|s| {
        s.ring_for(Kind::Alarm);
        // At the same moment there is no use in a second one.
        s.ring_for(Kind::Alarm);
        s.ring_for(Kind::Error);
    });
    let rung = app.look(|s| std::mem::take(&mut s.sounds.rung));
    assert_eq!(rung, [(Kind::Alarm, "Two notes")]);
    app.look(|s| s.set_mode(Mode::Usb));
}
