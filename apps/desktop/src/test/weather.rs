// SPDX-License-Identifier: MPL-2.0

//! Receives the picture of a weather satellite with the whole app, from a radio on the network that makes up its signal.

use gpui::TestAppContext;
use perfect_sdr_engine::made_up_weather::{Plan, bits, earth, signal};
use serde_json::{Value, json};

use super::{Device, Running};
use crate::weather::{TURN, VIEW, folder};

const PLACE: f64 = 137.9e6;
/// Samples per second of the made-up signal.
const RATE: u32 = 240_000;

/// Half a minute of a satellite that is a little beside its frequency, again and again.
fn radio() -> String {
    let plan = Plan {
        strips: 24,
        channels: [1, 2, 4],
        interleaved: false,
        quality: 60,
    };
    let sent = signal(&bits(plan, earth), false, RATE, 2_500.0).collect();
    super::digital::radio_with(vec![(PLACE, sent)], RATE)
}

fn files() -> Vec<String> {
    let all = std::fs::read_dir(folder().unwrap()).into_iter().flatten();
    let names = all.map(|f| f.unwrap().file_name().into_string().unwrap());
    let mut names: Vec<_> = names.collect();
    names.sort();
    names
}

fn weather(state: &Value, name: &str) -> f64 {
    state["weather"][name].as_f64().unwrap_or_default()
}

#[gpui::test]
fn receives_and_saves_the_picture_of_a_satellite(cx: &mut TestAppContext) {
    let address = radio();
    let mut app = Running::start(cx, Device::Computer);
    app.call("show", json!({"screen": "Weather"}));
    app.call("radio", json!({"action": "connect", "radio": address}));
    let error = app.try_call("weather", json!({"frequency_hz": 145.8e6}));
    assert!(error.unwrap_err().contains("137"));
    assert!(app.try_call("weather", json!({"save": true})).is_err());
    assert!(!app.look(|s| s.can_save_weather()));

    // From here the frequency is in the band already, but not the whole signal.
    app.call("receiver", json!({"frequency_hz": PLACE + 1.07e6}));
    app.wait(0.5);
    app.call("weather", json!({"frequency_hz": PLACE}));
    app.until("the signal is not found", |s| {
        s["weather"]["signal_found"] == true
    });
    let state = app.until("no picture", |s| weather(s, "lines") >= 40.0);
    assert_eq!(state["weather"]["receiving"], true, "{state}");
    assert_eq!(state["weather"]["symbols_per_second"], 72_000);
    assert!((weather(&state, "beside_hz") - 2_500.0).abs() < 300.0);
    let views = state["weather"]["views"].as_array().unwrap().clone();
    let expected = [
        "Automatic",
        "Color",
        "Visible light",
        "Near infrared",
        "Infrared (3.8 µm)",
    ];
    assert_eq!(views, expected);
    let shown = app.look(|s| s.shown_weather());
    assert_eq!(shown.title, "Receiving a picture");
    drop(shown);

    let error = app.try_call("weather", json!({"view": "X-rays"}));
    assert!(error.unwrap_err().contains("Color"));
    app.call("weather", json!({"view": "visible light"}));
    assert_eq!(app.look(|s| s.option(VIEW)), "Visible light");
    app.look(|s| s.toggle(TURN));
    app.wait(1.0);

    app.look(|s| s.save_this_weather());
    app.until("it is not saved", |_| files().len() == 4);
    let first = files();
    for ending in ["_color.png", "_visible.png", "_near-ir.png", "_ir.png"] {
        assert!(first.iter().any(|f| f.ends_with(ending)), "{first:?}");
    }
    // The saved ones are on the screen, and open with a click.
    let path = folder().unwrap().join(&first[0]);
    app.until("it is not listed", |s| {
        s["weather"]["lines"].as_u64() > Some(0)
    });
    let saved = app.call("weather", json!({"picture": first[0]}));
    assert!(saved.to_string().contains(&first[0]), "{saved}");
    app.look(|s| s.weather.wanted = Some(Some(path)));
    app.wait(3.0);
    assert_eq!(app.look(|s| s.shown_weather().title), "Saved picture");
    assert!(app.look(|s| s.weather.saved.iter().all(|w| w.image.is_some())));
    app.look(|s| s.weather.wanted = Some(None));

    // Another radio takes its place while the picture still grows. It goes into the same files.
    let radio = app.state()["radios"][0]["id"].clone();
    app.call("radio", json!({"action": "disconnect", "radio": radio}));
    assert_eq!(files(), first);
}
