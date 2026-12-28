// SPDX-License-Identifier: MPL-2.0

//! The shortwave stations in the whole app, with the made-up schedule of [`super::load`] and a made-up server.

use gpui::{Modifiers, TestAppContext, point, px};
use perfect_sdr_propagation::schedule::Season;
use serde_json::{Value, json};

use super::{Device, Running, web};
use crate::station::{Mode, Screen, now};
use crate::words::tests;
use crate::{broadcast, config};

fn stations(state: &Value) -> Vec<String> {
    let all = state["broadcasts"].as_array().unwrap().iter();
    all.map(|b| b["station"].as_str().unwrap().replace("Test Radio ", ""))
        .collect()
}

fn tuned(app: &mut Running) -> (f64, Mode) {
    app.look(|s| {
        let rx = &s.receivers[s.selected_on(Screen::Receive)];
        (rx.frequency, rx.mode)
    })
}

/// Shows the list on the Propagation screen.
fn open(app: &mut Running) {
    app.look(|s| match s.phone.on {
        true => s.open_broadcasts(),
        false => {
            s.show(Screen::Propagation);
            s.set_option(crate::propagation::VIEW, "Broadcast");
        }
    });
    app.wait(0.3);
}

#[gpui::test]
fn filters_and_tunes(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.call("set", json!({"values": {"Grid locator": "KN41"}}));
    app.wait(1.0);
    let state = app.call("broadcasts", json!({}));
    assert_eq!(
        (&state["known"], stations(&state)),
        (&json!(4), vec!["One".into(), "Two".into(), "Three".into()])
    );
    let first = &state["broadcasts"][0];
    assert_eq!(first["language"], "German, English");
    assert_eq!(
        (&first["target"], &first["on_now"], &first["mode"]),
        (&json!("Europe"), &json!(true), &json!("AM"))
    );
    let far = first["distance_km"].as_f64().unwrap();
    assert!((1000.0..2500.0).contains(&far), "{far}");
    assert_eq!(state["broadcasts"][2]["state"], "Perhaps on now");

    let mut shown = |given: Value| stations(&app.call("broadcasts", given));
    assert_eq!(shown(json!({"on_now": false})).len(), 4);
    assert_eq!(shown(json!({"band": "49 m"})), ["One"]);
    assert_eq!(
        shown(json!({"band": "All", "language": "Portuguese"})),
        ["Two"]
    );
    assert_eq!(
        shown(json!({"language": "All", "find": "PHILIPP"})),
        ["Three"]
    );
    assert_eq!(shown(json!({"find": "960"})), ["Four"]);
    assert_eq!(
        shown(json!({"find": "", "order": "Station"})),
        ["Four", "One", "Three", "Two"]
    );
    assert_eq!(
        shown(json!({"order": "Frequency", "frequency_khz": 9501})),
        ["Two", "Three"]
    );
    assert!(
        app.try_call("broadcasts", json!({"action": "tune"}))
            .is_err()
    );
    app.call(
        "broadcasts",
        json!({"action": "tune", "frequency_khz": 9502}),
    );
    assert_eq!(tuned(&mut app), (9.502e6, Mode::Am));
    // The two that share the frequency of the receiver, and nobody else.
    let here = app.call("broadcasts", json!({"on_my_frequency": true}));
    assert_eq!(stations(&here), ["Two", "Three"]);
    app.call(
        "broadcasts",
        json!({"on_my_frequency": false, "find": "one", "action": "tune"}),
    );
    assert_eq!(tuned(&mut app).0, 6.07e6);
}

#[gpui::test]
fn a_click_on_the_list_and_on_the_waterfall_tunes(cx: &mut TestAppContext) {
    for device in [Device::Computer, Device::Ipad, Device::Iphone] {
        let mut app = Running::start(cx, device);
        // From above until the line is hit. Those before it tune to another station.
        let size = device.size();
        let hit = (120..f32::from(size.height) as usize).step_by(14).any(|y| {
            open(&mut app);
            let place = point(size.width * 0.4, px(y as f32));
            app.cx.simulate_click(place, Modifiers::default());
            app.wait(0.1);
            tuned(&mut app) == (9.5e6, Mode::Am)
        });
        assert!(hit, "{device:?}");

        app.look(|s| s.show(Screen::Receive));
        app.wait(0.3);
        let names = app.look(|s| s.broadcast_flags(9.5e6, 100e3));
        let names: Vec<_> = names.iter().map(|f| f.call.to_string()).collect();
        assert_eq!(names, ["Test Radio Two", "Test Radio Three"]);
        app.look(|s| {
            let device = s.receivers[s.selected()].device;
            s.take_name(device, "Test Radio Three", 9.502e6);
        });
        assert_eq!(tuned(&mut app).0, 9.502e6);
        app.call("set", json!({"values": {broadcast::ON_SCOPE: false}}));
        assert!(app.look(|s| s.broadcast_flags(9.5e6, 100e3).is_empty()));
    }
}

/// The view and its window in every language, and everything in it pressed.
#[gpui::test]
fn the_list_is_drawn_everywhere(cx: &mut TestAppContext) {
    for device in Device::ALL {
        for language in ["Deutsch", "Türkçe"] {
            let mut app = Running::start(cx, device);
            let values =
                json!({"Language": language, "Show info buttons": true, "Grid locator": "KN41"});
            app.call("set", json!({"values": values}));
            app.listen();
            tests::missed();
            open(&mut app);
            app.look(|s| s.toggle(broadcast::ON_NOW));
            app.wait(0.1);
            app.look(|s| s.texts.insert(broadcast::FIND, "nobody".into()));
            app.wait(0.1);
            // Names, what is the same in every language, and the button of another view.
            let known = ["Test Radio", "EiBi", "Station", "Forecast", "Web "];
            let mut missed = app.look(|_| tests::missed());
            let units = [" km", " kHz", " UTC"];
            missed.retain(|t| {
                let same =
                    known.iter().any(|k| t.starts_with(k)) || units.iter().any(|u| t.ends_with(u));
                t.len() > 4 && !same
            });
            assert!(missed.is_empty(), "{language}, {device:?}: {missed:#?}");
        }
        let mut app = Running::start(cx, device);
        app.press(61, |s| {
            s.dialog = None;
            match s.phone.on {
                true => s.open_broadcasts(),
                false => {
                    s.show(Screen::Propagation);
                    s.set_option(crate::propagation::VIEW, "Broadcast");
                }
            }
        });
    }
}

#[gpui::test]
fn the_list_has_a_window_beside_the_waterfall(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.call("search", json!({"run": "Shortwave stations"}));
    app.wait(0.3);
    assert_eq!(app.look(|s| s.screen), Screen::Receive);
    assert!(app.look(|s| s.is_out(crate::windows::Module::Schedule)));
    open(&mut app);
    app.call(
        "window",
        json!({"window": "shortwave stations", "action": "back"}),
    );
    app.wait(0.3);
    assert!(!app.look(|s| s.is_out(crate::windows::Module::Schedule)));
}

#[gpui::test]
fn loads_the_schedule_when_somebody_looks(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let season = Season::at(now());
    let file = config::folder()
        .unwrap()
        .join("propagation")
        .join(season.file());
    std::fs::remove_file(&file).unwrap();
    app.look(|s| s.broadcasts = broadcast::Broadcasts::new());
    // Nobody has opened the list yet, and by hand nothing is loaded either.
    app.call("set", json!({"values": {"Propagation data": "By hand"}}));
    open(&mut app);
    app.wait(1.0);
    assert!(app.look(|s| !s.broadcasts.is_loading() && s.broadcasts.entries.is_empty()));
    // The first server has no file, as if its certificate was too old.
    let (first, _) = web(vec![("404 Not Found", "")]);
    let (second, asked) = web(vec![(
        "200 OK",
        "7300;0000-2400;;D;Test Radio Five;E;Eu;;1;;\n",
    )]);
    app.look(|s| s.broadcasts.servers = vec![format!("{first}/dx/"), format!("{second}/dx/")]);
    app.call("set", json!({"values": {"Propagation data": "By itself"}}));
    app.until("the schedule", |_| file.exists());
    app.wait(1.0);
    let asked = asked.join().unwrap();
    assert!(
        asked[0].starts_with(&format!("GET /dx/{} HTTP/1.1", season.file())),
        "{asked:?}"
    );
    let state = app.call("broadcasts", json!({}));
    assert_eq!(stations(&state), ["Five"]);
    assert!(
        state["source"]
            .as_str()
            .unwrap()
            .starts_with(&format!("EiBi {}, loaded ", season.name()))
    );
}
