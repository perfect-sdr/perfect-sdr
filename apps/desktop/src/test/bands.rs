// SPDX-License-Identifier: MPL-2.0

//! The band layouts in the whole app: which one counts, the band buttons, and what happens at the end of a band.

use gpui::TestAppContext;
use serde_json::{Value, json};

use super::transceiver::{allow, connected, has, until};
use super::{Device, Running};
use crate::bands::{self, AUTO, INSIDE, SOUND};
use crate::commands;
use crate::station::Mode;
use crate::transceiver::send::SOUND as CARD;

fn band<'a>(state: &'a Value, name: &str) -> &'a Value {
    let all = state["bands"].as_array().unwrap();
    all.iter().find(|b| b["name"] == name).unwrap()
}

fn tuned(app: &mut Running) -> (f64, Mode) {
    app.look(|s| s.receiver().map(|r| (r.frequency, r.mode)).unwrap())
}

#[gpui::test]
fn the_layout_belongs_to_the_place_of_the_station(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    for (grid, call, layout) in [
        ("KN41", "", "IARU Region 1"),
        ("FN31", "", "IARU Region 2"),
        ("PM95", "", "IARU Region 3"),
        ("", "JA1ABC", "IARU Region 3"),
        ("", "", "IARU Region 1"),
    ] {
        app.call(
            "set",
            json!({"values": {"Grid locator": grid, "Callsign": call}}),
        );
        let state = app.call("bands", json!({}));
        assert_eq!(state["layout"], layout, "{grid} {call}");
        assert_eq!(state["by_itself"], true);
    }
    // One that was chosen stays, wherever the station is, and after a restart.
    let state = app.call(
        "bands",
        json!({"action": "choose", "layout": "germany, class n"}),
    );
    assert_eq!(state["layout"], "Germany, class N");
    app.call("set", json!({"values": {"Grid locator": "FN31"}}));
    app.look(|s| s.save());
    let mut app = app.start_again(cx);
    let state = app.call("bands", json!({}));
    assert_eq!(
        (&state["layout"], &state["by_itself"]),
        (&json!("Germany, class N"), &json!(false))
    );
    let state = app.call("bands", json!({"action": "choose", "layout": "By itself"}));
    assert_eq!(state["layout"], "IARU Region 2");
    let error = app.try_call("bands", json!({"action": "choose", "layout": "Moon"}));
    assert!(error.unwrap_err().contains("no band layout"));
}

#[gpui::test]
fn a_band_button_remembers_three_places(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.call("receiver", json!({"frequency_hz": 145.5e6, "mode": "NFM"}));
    let go = |app: &mut Running, name: &str| {
        app.call("bands", json!({"action": "go", "band": name}));
        app.wait(0.2);
        tuned(app)
    };
    let first = go(&mut app, "2 m");
    let second = go(&mut app, "2 m");
    let third = go(&mut app, "2 m");
    assert!(first != second && second != third && first != third);
    assert_eq!(go(&mut app, "2 m"), first);
    // Where it was tuned is what it comes back to.
    app.call(
        "receiver",
        json!({"frequency_hz": 144.321e6, "mode": "USB"}),
    );
    app.wait(0.2);
    go(&mut app, "70 cm");
    assert_eq!(go(&mut app, "2 m"), (144.321e6, Mode::Usb));
    // Also after a restart.
    app.look(|s| s.save());
    let mut app = app.start_again(cx);
    let state = app.call("bands", json!({}));
    let places = &band(&state, "2 m")["receiver"];
    let now = places["now"].as_u64().unwrap() as usize;
    assert_eq!(
        places["places"][now],
        json!({"frequency_hz": 144.321e6, "mode": "USB"})
    );
}

#[gpui::test]
fn the_mode_and_a_sound_come_with_the_part_of_the_band(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.call("receiver", json!({"frequency_hz": 14.05e6, "mode": "USB"}));
    app.wait(0.2);
    let tune = |app: &mut Running, hz: f64| {
        app.look(|s| s.tune(hz));
        app.wait(0.2);
        tuned(app).1
    };
    // Off at first.
    assert_eq!(tune(&mut app, 14.2e6), Mode::Usb);
    app.call("set", json!({"values": {AUTO: true, SOUND: "Tone"}}));
    app.wait(6.0);
    assert_eq!(tune(&mut app, 14.03e6), Mode::Cw);
    assert_eq!(tune(&mut app, 14.035e6), Mode::Cw);
    assert_eq!(tune(&mut app, 14.2e6), Mode::Usb);
    // What somebody chose in a part stays there.
    app.call("receiver", json!({"mode": "AM"}));
    assert_eq!(tune(&mut app, 14.21e6), Mode::Am);
    let sounds = |app: &mut Running| app.look(|s| s.bands.sounds);
    assert_eq!(sounds(&mut app), 0);
    tune(&mut app, 14.4e6);
    assert_eq!(sounds(&mut app), 1);
    let state = app.call("bands", json!({}));
    assert_eq!(
        state["receiver"],
        json!({"where": "Outside the bands", "outside": true})
    );
    // Once, and not for every step.
    tune(&mut app, 14.41e6);
    assert_eq!(sounds(&mut app), 1);
}

#[gpui::test]
fn own_layouts_are_made_changed_and_taken_along(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.call(
        "bands",
        json!({"action": "choose", "layout": "IARU Region 1"}),
    );
    let set = json!({"action": "set_band", "band": "40 m", "to_khz": 7100});
    assert!(
        app.try_call("bands", set.clone())
            .unwrap_err()
            .contains("Copy")
    );
    let state = app.call("bands", json!({"action": "copy", "layout": "Mine"}));
    assert_eq!(
        (&state["layout"], &state["own"]),
        (&json!("Mine"), &json!(["Mine"]))
    );
    app.call(
        "bands",
        json!({"action": "set_band", "band": "40 m", "to_khz": 7100, "first_khz": 7050,
               "parts": "7000-7040 CW; 7040-7100 All"}),
    );
    for wrong in [
        json!({"action": "set_band", "band": "40 m", "from_khz": 7200}),
        json!({"action": "set_band", "band": "40 m", "parts": "6000-7040 CW"}),
        json!({"action": "set_band", "band": "40 m", "name": "20 m"}),
        json!({"action": "set_band", "band": "39 m"}),
        json!({"action": "delete", "layout": "IARU Region 1"}),
        json!({"action": "rename", "layout": "IARU Region 2"}),
    ] {
        assert!(app.try_call("bands", wrong.clone()).is_err(), "{wrong}");
    }
    app.call(
        "bands",
        json!({"action": "set_band", "band": "Harbour", "from_khz": 156000, "to_khz": 157000,
               "mode": "FM", "service": true}),
    );
    app.call(
        "bands",
        json!({"action": "set_band", "band": "20 m", "on": false}),
    );
    app.call(
        "bands",
        json!({"action": "move_band", "band": "Harbour", "step": -1}),
    );
    app.call("bands", json!({"action": "delete_band", "band": "15 m"}));
    let shown = app.look(|s| bands::shown(s));
    let has = |name: &str| shown.iter().any(|b| b.name == name);
    assert!(has("Harbour") && has("40 m") && !has("20 m") && !has("15 m"));
    app.call("bands", json!({"action": "rename", "layout": "At home"}));

    let state = app.call("bands", json!({}));
    let file = app.call("bands", json!({"action": "export"}));
    app.call("bands", json!({"action": "delete", "layout": "At home"}));
    let gone = app.call("bands", json!({}));
    assert_eq!(
        (&gone["own"], &gone["layout"]),
        (&json!([]), &json!("IARU Region 1"))
    );
    let again = app.call("bands", json!({"action": "import", "text": file["text"]}));
    assert_eq!(again["layout"], "At home");
    assert_eq!(again["bands"], state["bands"]);
    let twice = app.call("bands", json!({"action": "import", "text": file["text"]}));
    assert_eq!(twice["layout"], "At home 2");
    assert!(
        app.try_call("bands", json!({"action": "import", "text": "hello"}))
            .is_err()
    );
}

#[gpui::test]
fn nothing_is_sent_outside_of_the_layout(cx: &mut TestAppContext) {
    let (mut app, told) = connected(cx);
    app.look(|s| s.texts.insert(CARD, "test:radio".into()));
    allow(&mut app);
    app.call(
        "bands",
        json!({"action": "choose", "layout": "Germany, class N"}),
    );
    let send = |app: &mut Running| app.try_call("transceiver", json!({"action": "transmit"}));
    // The class for beginners has no 40 m.
    let error = send(&mut app).unwrap_err();
    assert!(error.contains("Germany, class N"), "{error}");
    let error = app.try_call("transceiver", json!({"action": "morse", "text": "TEST"}));
    assert!(error.is_err());
    assert!(!has(&told, "TX") && !has(&told, "TX0") && !has(&told, "TX1"));
    // A program cannot take that away, only the person.
    let _ = app.try_call("set", json!({"values": {INSIDE: false}}));
    let _ = app.try_call("search", json!({"run": INSIDE}));
    assert!(app.look(|s| s.is_on(INSIDE)));
    // In a layout that has the band it is sent.
    app.call(
        "bands",
        json!({"action": "choose", "layout": "IARU Region 1"}),
    );
    send(&mut app).unwrap();
    until(&mut app, "sends", |_| {
        told.lock().unwrap().iter().any(|t| t.starts_with("TX"))
    });
    app.call("transceiver", json!({"action": "stop"}));
    // Without the switch only what the radio itself allows counts.
    app.call(
        "bands",
        json!({"action": "choose", "layout": "Germany, class N"}),
    );
    app.look(|s| s.toggle(INSIDE));
    assert_eq!(app.look(|s| s.transceiver_may_send()), Ok(()));
}

#[gpui::test]
fn the_buttons_can_tune_the_transceiver(cx: &mut TestAppContext) {
    let (mut app, told) = connected(cx);
    app.wait(0.3);
    // It is in 40 m, so this is the next place there.
    app.call(
        "bands",
        json!({"action": "go", "band": "20 m", "transceiver": true}),
    );
    until(&mut app, "20 m", |s| {
        s["frequency_hz"] == 14.2e6 && s["mode"] == "USB"
    });
    app.call(
        "transceiver",
        json!({"frequency_hz": 14.02e6, "radio_mode": "CW"}),
    );
    until(&mut app, "CW", |s| {
        s["frequency_hz"] == 14.02e6 && s["mode"] == "CW"
    });
    app.wait(0.3);
    app.call(
        "bands",
        json!({"action": "go", "band": "40 m", "transceiver": true}),
    );
    until(&mut app, "40 m", |s| {
        s["frequency_hz"] == 7.1e6 && s["mode"] == "LSB"
    });
    app.wait(0.3);
    app.call(
        "bands",
        json!({"action": "go", "band": "20 m", "transceiver": true}),
    );
    until(&mut app, "back", |s| {
        s["frequency_hz"] == 14.02e6 && s["mode"] == "CW"
    });
    let state = app.call("bands", json!({"action": "next", "transceiver": true}));
    assert_eq!(state["transceiver_may_send"], true);
    until(&mut app, "next", |s| {
        s["frequency_hz"]
            .as_f64()
            .is_some_and(|hz| (18.068e6..18.168e6).contains(&hz))
    });
    assert!(has(&told, "FA00014200000"));
}

#[test]
fn the_tool_says_what_it_can() {
    let tool = commands::tools().find(|t| t.name == "bands").unwrap();
    assert!(!tool.arguments.is_empty());
}
