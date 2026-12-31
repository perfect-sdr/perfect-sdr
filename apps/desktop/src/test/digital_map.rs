// SPDX-License-Identifier: MPL-2.0

//! The map of the Digital screen and its views, with the made-up stations of a sample radio.

use gpui::TestAppContext;
use serde_json::{Value, json};

use super::{Device, Running};
use crate::digital::map::{HEARD, HEARS, MAP, NEEDED, OPEN, PARTS, SHOWS, SHOWS_CHOICES, View};
use crate::station::now;
use perfect_sdr_cluster::web::Report;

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
        for shows in SHOWS_CHOICES {
            app.call("set", json!({"values": {SHOWS: *shows}}));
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

/// Nobody is asked about the callsign until somebody wants that. Then every station that reported it is on the map
/// once, and those of the band are told apart.
#[gpui::test]
fn who_hears_me_is_asked_only_on_request(cx: &mut TestAppContext) {
    let mut app = started(cx, Device::Computer);
    app.call(
        "set",
        json!({"values": {"Callsign": "Q0ABC", SHOWS: HEARS}}),
    );
    let report = |receiver: &str, grid: &str, frequency: f64| Report {
        sender: "Q0ABC".into(),
        sender_grid: "IO91".into(),
        receiver: receiver.into(),
        receiver_grid: grid.into(),
        frequency,
        mode: "FT8".into(),
        time: now(),
        level: Some(-12),
    };
    let reports = vec![
        report("Q3XYZ", "JO40", 14_075_100.0),
        report("Q3XYZ", "JO40", 14_075_300.0),
        report("Q5XYZ", "PM95", 7_075_000.0),
        report("Q6XYZ", "", 14_075_000.0),
    ];
    app.look(|s| s.cluster.spots.heard_by = reports);
    let state = app.call("ft8", json!({"view": "With map"}));
    let air = &state["screen"]["air"];
    assert_eq!(air["asks_who_hears_me"], false);
    assert_eq!(air["hears_me"], json!([]));
    assert_eq!(state["screen"]["words"], "Nobody is asked yet");
    app.wait(0.3);
    app.call("set", json!({"values": {"PSK Reporter": "Who hears me"}}));
    let state = app.call("ft8", json!({}));
    let heard = state["screen"]["air"]["hears_me"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(heard.len(), 2, "{heard:?}");
    let of = |call: &str| heard.iter().find(|h| h["callsign"] == call).unwrap();
    assert_eq!(of("Q3XYZ")["on_this_band"], true);
    assert_eq!(of("Q5XYZ")["on_this_band"], false);
    assert!(of("Q5XYZ")["km"].as_f64().unwrap() > 9000.0);
    let words = state["screen"]["words"].as_str().unwrap();
    assert!(
        words.starts_with("2 stations hear you, 1 on this band"),
        "{words}"
    );
    app.wait(0.3);
}

/// The band reports are loaded for the map, and it tells how the band of the screen is.
#[gpui::test]
fn the_map_tells_how_far_the_band_reaches(cx: &mut TestAppContext) {
    let mut app = started(cx, Device::Computer);
    assert!(!app.look(|s| s.shows_open_bands()));
    app.call("set", json!({"values": {SHOWS: OPEN}}));
    app.call("ft8", json!({"view": "Large map"}));
    assert!(app.look(|s| s.shows_open_bands()));
    let files = app.look(|s| s.wanted_files());
    assert!(files.contains(&crate::propagation_data::File::Reports));
    assert_eq!(app.look(|s| s.digital_band()), Some(4));
    app.wait(2.0);
    let state = app.call("ft8", json!({}));
    let words = state["screen"]["words"].as_str().unwrap().to_string();
    match app.look(|s| s.open_band().map(|(_, o)| o.heard.len())) {
        Some(fields) => {
            assert_eq!(state["screen"]["air"]["open_band"]["band"], "20 m");
            assert_eq!(
                state["screen"]["air"]["open_band"]["fields_reached"],
                fields
            );
            assert!(words.starts_with("20 m: "), "{words}");
        }
        None => assert_eq!(words, "No band reports yet"),
    }
}

/// Somebody builds a screen of their own, saves it under a name and finds it again.
#[gpui::test]
fn an_own_view_is_saved_and_found_again(cx: &mut TestAppContext) {
    let mut app = started(cx, Device::Computer);
    app.call("ft8", json!({"view": "With map"}));
    app.look(|s| s.toggle_digital_part(crate::digital::map::LIST));
    app.call("set", json!({"values": {SHOWS: NEEDED}}));
    let state = app.call("ft8", json!({"save_view": "Grid hunt"}));
    assert_eq!(state["screen"]["saved_views"], json!(["Grid hunt"]));
    assert_eq!(state["screen"]["saved_view"], "Grid hunt");
    assert_eq!(state["screen"]["view"], Value::Null);

    let state = app.call("ft8", json!({"view": "Simple"}));
    assert_eq!(state["screen"]["saved_view"], Value::Null);
    assert_eq!(state["screen"]["parts"]["Who is on the air"], true);
    app.wait(0.2);
    let state = app.call("ft8", json!({"view": "Grid hunt"}));
    assert_eq!(state["screen"]["saved_view"], "Grid hunt");
    assert_eq!(state["screen"]["parts"]["Who is on the air"], false);
    assert_eq!(state["screen"]["parts"]["Map"], true);
    assert_eq!(state["screen"]["map_shows"], NEEDED);
    app.wait(0.2);

    // The same name replaces, a ready view's name and an empty one are refused.
    app.call("ft8", json!({"view": "Large map"}));
    let state = app.call("ft8", json!({"save_view": " Grid hunt "}));
    assert_eq!(state["screen"]["saved_views"], json!(["Grid hunt"]));
    assert_eq!(state["screen"]["view"], "Large map");
    for bad in ["simple", "  ", "a|b"] {
        app.try_call("ft8", json!({ "save_view": bad }))
            .unwrap_err();
    }

    // The field and its button do the same, and the list in View draws.
    app.look(|s| {
        s.set_digital_view(View::Messages);
        s.texts
            .insert(crate::digital::map::NAME_OF_VIEW, "Everything".into());
        s.press_save_view();
        assert_eq!(s.text(crate::digital::map::NAME_OF_VIEW), "");
        s.press_save_view();
        assert!(s.notice.is_some(), "an empty name is answered");
    });
    app.wait(0.2);
    let state = app.call("ft8", json!({"delete_view": "Grid hunt"}));
    assert_eq!(state["screen"]["saved_views"], json!(["Everything"]));
    let gone = json!({"delete_view": "Grid hunt"});
    let error = app.try_call("ft8", gone).unwrap_err();
    assert!(error.contains("Grid hunt"), "{error}");
}

/// The map leaves the screen for a window of its own and comes back.
#[gpui::test]
fn the_map_gets_a_window_of_its_own(cx: &mut TestAppContext) {
    let mut app = started(cx, Device::Computer);
    app.call("ft8", json!({"view": "With map"}));
    assert!(app.look(|s| s.has_digital_part(MAP)));
    app.call("window", json!({"window": "digital map", "action": "out"}));
    app.wait(0.3);
    let state = app.call("ft8", json!({}));
    assert_eq!(state["screen"]["map_in_own_window"], true);
    assert!(!app.look(|s| s.has_digital_part(MAP)), "not twice");
    assert_eq!(
        stations(&state).len(),
        stations(&app.call("ft8", json!({}))).len()
    );
    // It still follows the list after the screen changed.
    app.call("show", json!({"screen": "Receive"}));
    app.wait(0.2);
    app.call("show", json!({"screen": "FT8"}));
    app.call("window", json!({"window": "digital map", "action": "back"}));
    app.wait(0.2);
    assert!(app.look(|s| s.has_digital_part(MAP)));
}
