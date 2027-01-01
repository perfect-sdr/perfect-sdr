// SPDX-License-Identifier: MPL-2.0

//! WSPR on the screen of the quick contacts: the list of beacons, the map, and the own signal.

use gpui::TestAppContext;
use serde_json::{Value, json};

use super::{Device, Running};
use crate::ft8::send::wspr::POWER;

fn started(cx: &mut TestAppContext, device: Device) -> Running {
    let mut app = Running::start(cx, device);
    let own = json!({"values": {"Callsign": "Q0OWN", "Grid locator": "JN58"}});
    app.call("set", own);
    app.call("show", json!({"screen": "FT8"}));
    let start = json!({"action": "start", "mode": "WSPR", "frequency_hz": 14.0956e6});
    app.call("ft8", start);
    app
}

fn heard(state: &Value) -> Vec<Value> {
    state["heard"].as_array().unwrap().clone()
}

/// Everybody who was read is in the list with place, power and distance, and on the map. A contact cannot be begun.
#[gpui::test]
fn beacons_are_listed_with_place_and_power(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = started(cx, device);
        app.until("nothing is read", |s| {
            s["ft8"]["wspr"]["signals"] != json!(0)
        });
        let state = app.call("ft8", json!({"view": "With map"}));
        assert_eq!(state["mode"], "WSPR");
        let all = heard(&state);
        assert!(all.len() >= 2, "{all:?}");
        for one in &all {
            assert_eq!(one["mode"], "WSPR");
            assert!(one["from"].as_str().unwrap().starts_with('Q'), "{one}");
            assert_eq!(one["grid"].as_str().unwrap().len(), 4, "{one}");
            assert!(one["power"].as_str().unwrap().ends_with('W'), "{one}");
            assert!(one["km"].as_f64().unwrap() > 100.0, "{one}");
            let tone = one["tone_hz"].as_f64().unwrap();
            assert!((1_400.0..=1_600.0).contains(&tone), "{one}");
        }
        let placed = state["screen"]["stations"].as_array().unwrap();
        assert_eq!(placed.len(), all.len());
        assert_eq!(placed[0]["grid"], all[0]["grid"]);
        app.wait(0.2);
        let error = app.try_call("ft8", json!({"action": "call"})).unwrap_err();
        assert!(error.contains("WSPR"), "{error}");
        // Back in FT8 the list holds its messages again.
        let state = app.call("ft8", json!({"mode": "FT8"}));
        assert_eq!(state["wspr"], json!(null));
        assert!(heard(&state).iter().all(|h| h["mode"] == "FT8"));
        app.wait(0.2);
    }
}

/// The own signal waits for the next turn, goes into a recording, and can be ended.
#[gpui::test]
fn the_own_signal_goes_out_once_in_the_next_turn(cx: &mut TestAppContext) {
    let mut app = started(cx, Device::Computer);
    let state = app.call("ft8", json!({}));
    assert_eq!(state["wspr"]["own"], "Q0OWN JN58 37");
    assert_eq!(state["wspr"]["waits"], false);
    app.call("set", json!({"values": {POWER: "1 W"}}));
    // At an even minute the signal would begin at once and never wait.
    app.look(|s| s.be_inside_wspr_turn());
    let state = app.call("ft8", json!({"action": "beacon"}));
    assert_eq!(state["wspr"]["own"], "Q0OWN JN58 30");
    assert_eq!(state["wspr"]["waits"], true);
    assert_eq!(state["wspr"]["on_the_air"], false);
    assert!(app.look(|s| s.is_wspr_sending()));
    app.wait(0.2);
    app.look(|s| s.begin_wspr_turn());
    app.until("the signal does not begin", |s| {
        s["ft8"]["wspr"]["now"] == json!(true)
    });
    let state = app.call("ft8", json!({}));
    assert_eq!(state["wspr"]["waits"], false);
    let status = state["wspr"]["status"].as_str().unwrap();
    assert!(status.starts_with("Into a recording now at"), "{status}");
    app.wait(0.2);
    let state = app.call("ft8", json!({"action": "stop_sending"}));
    assert_eq!(state["wspr"]["now"], false);
    assert!(!app.look(|s| s.is_wspr_sending()));
    // A callsign with a stroke or a long ending does not fit into the message, and nothing waits then.
    for call in ["Q0OWN/P", "Q0LONG"] {
        app.call("set", json!({"values": {"Callsign": call}}));
        assert!(app.try_call("ft8", json!({"action": "beacon"})).is_err());
    }
    let error = app
        .try_call("ft8", json!({"action": "beacon"}))
        .unwrap_err();
    assert!(error.contains("three letters"), "{error}");
    assert_eq!(app.call("ft8", json!({}))["wspr"]["waits"], false);
    // In another mode there is no beacon.
    app.call("ft8", json!({"mode": "FT4"}));
    let error = app
        .try_call("ft8", json!({"action": "beacon"}))
        .unwrap_err();
    assert!(error.contains("WSPR"), "{error}");
}
