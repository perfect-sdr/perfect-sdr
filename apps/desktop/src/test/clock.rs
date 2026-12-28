// SPDX-License-Identifier: MPL-2.0

//! The app and a made-up time server.

use std::sync::atomic::Ordering::Relaxed;

use gpui::TestAppContext;
use serde_json::json;

use super::{Device, Running};
use crate::clock_check::{self as clock, server};
use crate::station::now;
use crate::windows::START_FULL;

#[gpui::test]
fn the_clock_is_compared_and_corrected(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let right = server::start(4.0, 2);
    app.call("set", json!({"values": {clock::SERVER: right.place}}));
    app.call("show", json!({"screen": "FT8"}));
    app.look(|s| s.read_ft8_at(14.074e6));
    app.wait(1.0);
    // Nobody is asked before somebody wants it.
    assert_eq!(right.asked.load(Relaxed), 0);
    assert_eq!(app.look(|s| s.true_now() - now()).round(), 0.0);
    app.look(|s| s.compare_clock());
    let state = app.until("compared", |s| s["clock"]["seconds_behind"].is_number());
    let behind = state["clock"]["seconds_behind"].as_f64().unwrap();
    assert!((behind - 4.0).abs() < 0.3, "{behind}");
    assert_eq!(state["clock"]["corrected"], true);
    let words = app.look(|s| s.clock_words());
    assert!(
        words.starts_with("It is ") && words.ends_with("behind, corrected here"),
        "{words}"
    );
    let moved = app.look(|s| s.true_now() - now());
    assert!((moved - behind).abs() < 0.01, "{moved}");
    let warns = |app: &mut Running| app.look(|s| s.ft8_words().contains("s behind, set it"));
    assert!(!warns(&mut app));
    // Without the correction the screen warns at once.
    app.call("set", json!({"values": {clock::FOLLOW: false}}));
    assert_eq!(app.look(|s| s.true_now() - now()).round(), 0.0);
    assert!(warns(&mut app));

    // A server that is gone leaves what is known.
    app.call(
        "set",
        json!({"values": {clock::SERVER: "127.0.0.1:9", clock::FOLLOW: true}}),
    );
    app.look(|s| s.compare_clock());
    app.until("no answer", |s| s["clock"]["problem"].is_string());
    assert!(app.look(|s| s.true_now() - now()) > 3.0);
    let refused = app.try_call("set", json!({"values": {clock::SERVER: "a b"}}));
    assert!(refused.is_err());
}

#[gpui::test]
fn it_is_compared_by_itself(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let right = server::start(0.0, 1);
    let values =
        json!({clock::SERVER: right.place, clock::ITSELF: true, clock::FORMAT: "12 hours"});
    app.call("set", json!({"values": values}));
    let state = app.until("compared", |s| s["clock"]["seconds_behind"].is_number());
    let shown = state["clock"]["shown"].as_str().unwrap();
    assert!(shown.ends_with("M UTC"), "{shown}");
    // Once is enough for an hour.
    app.wait(3.0);
    assert!(right.asked.load(Relaxed) <= 3);
    app.look(|s| s.save());
    let mut app = app.start_again(cx);
    app.until("compared again", |s| {
        s["clock"]["seconds_behind"].is_number()
    });
}

#[gpui::test]
fn begins_in_full_screen_if_it_shall(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let full = |app: &mut Running| app.look(|s| crate::windows::starts_full(&s.config));
    assert!(!full(&mut app));
    app.call("set", json!({"values": {START_FULL: true}}));
    app.look(|s| s.save());
    let mut app = app.start_again(cx);
    assert!(full(&mut app));
    app.call("set", json!({"values": {START_FULL: false}}));
    app.look(|s| s.save());
    assert!(!full(&mut app));
}
