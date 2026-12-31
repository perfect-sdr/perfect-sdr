// SPDX-License-Identifier: MPL-2.0

//! The map of the Digital screen and its views, with the made-up stations of a sample radio.

use gpui::TestAppContext;
use serde_json::{Value, json};

use super::{Device, Running};
use crate::digital::map::{HEARD, MAP, NEEDED, PARTS, SHOWS, View};

fn started(cx: &mut TestAppContext, device: Device) -> Running {
    let mut app = Running::start(cx, device);
    app.call("set", json!({"values": {"Grid locator": "IO91"}}));
    app.call("show", json!({"screen": "FT8"}));
    let start = json!({"action": "start", "mode": "FT8", "frequency_hz": 14.074e6});
    app.call("ft8", start);
    app
}

fn stations(state: &Value) -> Vec<Value> {
    state["screen"]["stations"].as_array().unwrap().clone()
}

#[gpui::test]
fn the_screen_is_simple_until_a_view_is_chosen(cx: &mut TestAppContext) {
    let mut app = started(cx, Device::Computer);
    let state = app.call("ft8", json!({}));
    assert_eq!(state["screen"]["view"], "Simple");
    assert_eq!(state["screen"]["parts"]["Map"], false);
    assert!(!app.look(|s| s.has_digital_part(MAP)));
    for (view, name) in View::ALL {
        let state = app.call("ft8", json!({ "view": name }));
        assert_eq!(state["screen"]["view"], name);
        assert_eq!(app.look(|s| s.digital_view()), Some(view));
        app.wait(0.2);
    }
    let error = app.try_call("ft8", json!({"view": "Round"})).unwrap_err();
    assert!(error.contains("With map"), "{error}");
    // A part by itself makes a view of one's own, and the last part stays.
    app.call("ft8", json!({"view": "With map"}));
    app.look(|s| s.toggle_digital_part(PARTS[0].0));
    assert_eq!(app.look(|s| s.digital_view()), Some(View::LargeMap));
    app.look(|s| s.toggle_digital_part(PARTS[2].0));
    assert_eq!(app.look(|s| s.digital_view()), None);
    app.wait(0.2);
    app.look(|s| {
        let shown = PARTS.iter().filter(|p| s.has_digital_part(p.0));
        let shown: Vec<_> = shown.map(|p| p.0).collect();
        shown
            .into_iter()
            .for_each(|part| s.toggle_digital_part(part));
    });
    let left = app.look(|s| PARTS.iter().filter(|p| s.has_digital_part(p.0)).count());
    assert_eq!(left, 1);
    app.wait(0.2);
}

#[gpui::test]
fn the_map_shows_who_is_heard_and_which_grids_are_missing(cx: &mut TestAppContext) {
    let mut app = started(cx, Device::Computer);
    let state = app.call("ft8", json!({"view": "With map"}));
    let heard = stations(&state);
    assert!(heard.len() > 4, "{heard:?}");
    // Everybody is where the grid says, and nobody is there twice.
    let far = heard.iter().find(|h| h["grid"] == "PM95").expect("Japan");
    assert!((far["latitude"].as_f64().unwrap() - 35.5).abs() < 0.01);
    assert!((far["longitude"].as_f64().unwrap() - 139.0).abs() < 0.01);
    let mut calls: Vec<_> = heard.iter().map(|h| h["callsign"].to_string()).collect();
    calls.sort();
    calls.dedup();
    assert_eq!(calls.len(), heard.len());
    assert!(heard.iter().all(|h| h["new_grid"] == true));
    assert_eq!(state["screen"]["map_shows"], HEARD);
    app.wait(0.3);
    // A press on a mark chooses the station of the list.
    app.look(|s| s.choose_on_digital_map(0));
    let chosen = app.look(|s| s.ft8_partner());
    assert_eq!(json!(chosen), heard[0]["callsign"]);
    // A contact with one of the squares, and it is no longer new.
    app.call("log_contact", json!({"call": "Q9XYZ", "grid": "PM95"}));
    app.call("set", json!({"values": {SHOWS: NEEDED}}));
    app.wait(0.3);
    let state = app.call("ft8", json!({}));
    let grids = &state["screen"]["grids"];
    assert_eq!(
        (&grids["worked"], &grids["confirmed"]),
        (&json!(1), &json!(0))
    );
    let new = stations(&state);
    let new = new.iter().filter(|h| h["new_grid"] == true).count();
    assert_eq!(new, heard.len() - 1);
    assert_eq!(grids["new_on_the_air"], json!(new));
    assert!(
        state["screen"]["words"]
            .as_str()
            .unwrap()
            .contains("1 worked")
    );
}

/// Every device draws every view, in both kinds of map. A phone has pages instead and no map.
#[gpui::test]
fn every_device_draws_every_view(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = started(cx, device);
        for shows in [HEARD, NEEDED] {
            app.call("set", json!({"values": {SHOWS: shows}}));
            for (_, name) in View::ALL {
                app.call("ft8", json!({ "view": name }));
                app.wait(0.2);
            }
        }
        app.call("ft8", json!({"view": "With map"}));
        app.call("set", json!({"values": {"Map view": "Around me"}}));
        app.wait(0.2);
        app.look(|s| s.set_digital_view(View::Simple));
    }
}
