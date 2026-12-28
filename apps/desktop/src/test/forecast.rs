// SPDX-License-Identifier: MPL-2.0

//! The forecast, the beacons and who heard the own WSPR signal.

use gpui::TestAppContext;
use perfect_sdr_dsp::beacon::Tones;
use perfect_sdr_dsp::morse::key;
use perfect_sdr_propagation::beacons::BEACONS;
use serde_json::{Value, json};

use super::{Device, Running, web};
use crate::beacon_watch::NOTICE;
use crate::forecast::{GOAL, WAY};
use crate::forecast_layers::LAYERS;
use crate::station::now;
use crate::words::tests;
use crate::wspr_own::ASK;

fn open(app: &mut Running, view: &'static str) {
    app.look(|s| {
        s.dialog = None;
        s.show_air(view);
    });
    app.wait(0.1);
}

fn texts(app: &mut Running) -> String {
    let all = app.heard();
    let all = all.iter().map(|n| format!("{} {}", n.name, n.value));
    all.collect::<Vec<_>>().join("\n")
}

#[gpui::test]
fn tells_when_a_contact_is_likely(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let nowhere = app.try_call("forecast", json!({"to": "JO40"}));
    assert!(nowhere.unwrap_err().contains("grid locator"));
    app.call("set", json!({"values": {"Grid locator": "KN41"}}));
    app.wait(1.5);
    let state = app.call("forecast", json!({"to": "jo40", "show": true}));
    assert_eq!(state["to"], "JO40");
    let km = state["km"].as_f64().unwrap();
    assert!((1700.0..2000.0).contains(&km), "{km}");
    assert!((state["bearing"].as_f64().unwrap() - 309.0).abs() < 2.0);
    let bands = state["bands"].as_array().unwrap();
    assert_eq!(bands.len(), 10);
    for band in bands {
        let hours = band["percent_by_utc_hour"].as_array().unwrap();
        assert_eq!(hours.len(), 24);
        let fine = |v: &Value| v.as_f64().is_some_and(|v| (0.0..=100.0).contains(&v));
        assert!(hours.iter().all(fine), "{band}");
    }
    // 40 m reaches Germany at some hour of every day, and 6 m does not in this way.
    let best = |band: &Value| {
        let hours = band["percent_by_utc_hour"].as_array().unwrap().iter();
        hours.map(|v| v.as_f64().unwrap()).fold(0.0, f64::max)
    };
    assert!(best(&bands[2]) > 50.0, "{}", bands[2]);
    assert!(best(&bands[9]) < 5.0, "{}", bands[9]);
    assert_eq!(app.look(|s| s.text(GOAL).to_string()), "JO40");

    // The other way around, over the switch in the app too.
    let long = app.call("forecast", json!({"long_path": true, "show": true}));
    let whole = km + long["km"].as_f64().unwrap();
    assert!((whole - 40_030.0).abs() < 10.0, "{whole}");
    assert_eq!(app.look(|s| s.option(WAY)), "Long path");

    // More power never makes it worse.
    let sum = |state: &Value| -> f64 {
        let bands = state["bands"].as_array().unwrap().iter();
        let hours = bands.flat_map(|b| b["percent_by_utc_hour"].as_array().unwrap());
        hours.map(|v| v.as_f64().unwrap()).sum()
    };
    let weak = app.call("set", json!({"values": {"Forecast power": "1 W"}}));
    assert_ne!(weak, Value::Bool(false));
    let weak = sum(&app.call("forecast", json!({"to": "JO40", "long_path": false})));
    app.call("set", json!({"values": {"Forecast power": "1000 W"}}));
    let strong = sum(&app.call("forecast", json!({"to": "JO40", "long_path": false})));
    assert!(strong > weak * 1.2, "{strong}, {weak}");

    // Callsigns and how they begin.
    for (typed, country) in [
        ("ja1abc", "Japan"),
        ("JA", "Japan"),
        ("W1AW", "United States"),
    ] {
        let state = app.call("forecast", json!({"to": typed}));
        let found = state["country"].as_str().unwrap();
        assert!(found.contains(country), "{typed}: {found}");
    }
    assert!(app.try_call("forecast", json!({"to": "§§"})).is_err());

    // Without a place: every band by day and night, and to each part of the world.
    app.look(|s| s.clear_goal());
    let state = app.call("forecast", json!({}));
    let band = &state["bands"][4];
    assert!(band["day"].is_string() && band["night"].is_string());
    assert_eq!(band["now_percent_to"].as_object().unwrap().len(), 7);
}

#[gpui::test]
fn takes_the_place_from_elsewhere(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.call("set", json!({"values": {"Grid locator": "KN41"}}));
    app.wait(1.5);
    app.look(|s| {
        s.forecast_at((35.7, 139.7));
        assert!(s.text(GOAL).starts_with("PM95"), "{}", s.text(GOAL));
        s.texts.insert("Call", "JA1ABC".into());
        s.forecast_to_log();
        assert_eq!(s.text(GOAL), "JA1ABC");
        let goal = s.forecast_goal().unwrap();
        let outlook = s.forecast_to(goal.at, false).unwrap();
        assert_eq!(outlook.hours.len(), 24);
        let again = s.forecast_to(goal.at, false).unwrap();
        assert!(
            std::rc::Rc::ptr_eq(&outlook, &again),
            "it is worked out once"
        );
    });
    // The layers for the map have something to draw.
    for layer in LAYERS {
        app.call("set", json!({"values": {layer: true}}));
    }
    app.look(|s| {
        for face in [
            crate::world::Face::Flat,
            crate::world::Face::Around(perfect_sdr_propagation::around::Around::new((41.0, 29.0))),
        ] {
            assert!(s.has_layers(&face) >= 5);
        }
    });
}

/// Every device draws both views, with and without a place, and a screen reader knows every button.
#[gpui::test]
fn draws_forecast_and_beacons(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = Running::start(cx, device);
        app.fill();
        app.call("set", json!({"values": {"Callsign": "Q1ABC"}}));
        app.listen();
        for goal in ["", "JA1ABC", "???"] {
            app.look(|s| s.set_goal(goal.into()));
            open(&mut app, "Forecast");
            let texts = texts(&mut app);
            let wanted = match goal {
                "" => "By day",
                "JA1ABC" => "Japan",
                _ => "no callsign",
            };
            assert!(texts.contains(wanted), "{device:?}, {goal}: {texts}");
        }
        open(&mut app, "Beacons");
        let texts = texts(&mut app);
        for beacon in &BEACONS {
            assert!(texts.contains(beacon.call), "{device:?}: {texts}");
        }
        for view in ["Forecast", "Beacons"] {
            app.look(|s| s.set_goal("JA1ABC".into()));
            app.press(110, |s| {
                s.dialog = None;
                s.show_air(view);
            });
        }
    }
}

/// What the new pages say needs a line in both files of assets/words.
#[gpui::test]
fn forecast_speaks_other_languages(cx: &mut TestAppContext) {
    for language in ["Deutsch", "Türkçe"] {
        for device in Device::ALL {
            let mut app = Running::start(cx, device);
            app.fill();
            let values = json!({"Language": language, "Show info buttons": true});
            app.call("set", json!({"values": values}));
            app.listen();
            tests::missed();
            for goal in ["", "JO40", "???"] {
                app.look(|s| s.set_goal(goal.into()));
                open(&mut app, "Forecast");
            }
            app.look(|s| s.set_goal(String::new()));
            for own in [false, true] {
                app.call("set", json!({"values": {ASK: own}}));
                open(&mut app, "Beacons");
            }
            app.call("beacons", json!({"follow": "OH2B"}));
            open(&mut app, "Beacons");
            for (_, text) in crate::forecast::HELP
                .iter()
                .chain(crate::forecast_layers::HELP)
                .chain(crate::beacon_watch::HELP)
                .chain(crate::wspr_own::HELP)
            {
                app.look(|_| crate::words::t(*text));
            }
            let mut missed = app.look(|_| tests::missed());
            missed.retain(|t| {
                let long = |w: &&str| w.len() > 3 && w.chars().all(|c| c.is_ascii_lowercase());
                t.split(' ').any(|w| long(&w))
            });
            assert!(missed.is_empty(), "{language}, {device:?}: {missed:#?}");
        }
    }
}

/// The sound of a turn, with four dashes of which each is a tenth of the one before.
fn turn(call: &str, loud: f32) -> Vec<perfect_sdr_engine::BeaconFrame> {
    let second = perfect_sdr_dsp::AUDIO_RATE as usize;
    let mut down = key(call, 22.0);
    for watts in [100.0f32, 10.0, 1.0, 0.1] {
        down.extend(std::iter::repeat_n((watts / 100.0).sqrt(), second));
        down.extend(std::iter::repeat_n(0.0, second / 6));
    }
    down.resize(10 * second, 0.0);
    let mut state = 7u32;
    let mut noise = || {
        let mut sum = 0.0;
        for _ in 0..12 {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            sum += (state >> 8) as f32 / (1u32 << 24) as f32;
        }
        sum - 6.0
    };
    let step = std::f32::consts::TAU * 700.0 / second as f32;
    let sound: Vec<f32> = down
        .iter()
        .enumerate()
        .map(|(i, d)| 0.05 * (noise() + loud * d * ((i % second) as f32 * step).sin()))
        .collect();
    let mut tones = Tones::default();
    tones.process(&sound);
    tones.frames()
}

#[gpui::test]
fn notices_a_beacon_by_itself(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.call("set", json!({"values": {"Grid locator": "KN41"}}));
    app.wait(1.5);
    assert_eq!(app.state()["switches"][NOTICE], true);
    // A turn of OH2B on 20 m, and one with only noise after it. OH2B is the 14th.
    let round = (now() / 180.0).floor() * 180.0 - 180.0;
    app.look(|s| {
        // 10 dB in 2.5 kHz: three dashes are heard.
        let loud = (2.0f32 * 2500.0 / 24_000.0 * 10.0).sqrt();
        s.air.beacons.examine(turn("OH2B", loud), 0, round + 130.0);
        s.air.beacons.examine(turn("CS3B", 0.0), 0, round + 140.0);
        // Too short to say anything.
        s.air.beacons.examine(Vec::new(), 0, round + 150.0);
    });
    let mut tries = 0;
    let state = loop {
        app.wait(0.5);
        let state = app.call("beacons", json!({}));
        if state["beacons"][14]["bands"][0]["listened_24_h"] == 1
            && state["beacons"][13]["bands"][0]["listened_24_h"] == 1
        {
            break state;
        }
        tries += 1;
        assert!(tries < 200, "{state}");
        std::thread::sleep(std::time::Duration::from_millis(50));
    };
    let oh2b = &state["beacons"][13];
    assert_eq!(oh2b["call"], "OH2B");
    assert_eq!(oh2b["bands"][0]["last_heard"]["dashes"], 3, "{oh2b}");
    assert_eq!(state["beacons"][14]["bands"][0]["heard_24_h"], 0);
    assert_eq!(state["beacons"][15]["bands"][0]["listened_24_h"], 0);
    // It is still known after a start.
    let mut app = app.start_again(cx);
    let state = app.call("beacons", json!({}));
    assert_eq!(state["beacons"][13]["bands"][0]["last_heard"]["dashes"], 3);
}

#[gpui::test]
fn follows_a_beacon_from_band_to_band(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.call("show", json!({"screen": "Propagation"}));
    assert!(app.try_call("beacons", json!({"follow": "Q1ABC"})).is_err());
    let state = app.try_call("beacons", json!({"follow": "oh2b"}));
    match state {
        Ok(state) => {
            assert_eq!(state["following"], "OH2B");
            app.wait(0.5);
            let state = app.call("beacons", json!({"follow": "none"}));
            assert_eq!(state["following"], Value::Null);
        }
        Err(e) => assert!(e.contains("reach"), "{e}"),
    }
}

#[gpui::test]
fn asks_who_heard_the_own_wspr_only_if_told(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let time = now() as u64 - 600;
    let answer = format!("{time}\t14\tW1XYZ\tFN42\t42.5\t-71\t7800\t-21\t23\n");
    let (server, asked) = web(vec![("200 OK", Box::leak(answer.into_boxed_str()))]);
    app.look(|s| s.air.wspr.server = Some(server));
    app.call(
        "set",
        json!({"values": {"Callsign": "Q1ABC", "Grid locator": "KN41"}}),
    );
    app.call("show", json!({"screen": "Propagation"}));
    app.wait(2.0);
    let state = app.call("beacons", json!({}));
    assert_eq!(state["who_heard_my_wspr"]["on"], false);
    assert!(!asked.is_finished(), "nobody was asked");
    app.call("set", json!({"values": {ASK: true}}));
    let mut tries = 0;
    while app.look(|s| s.my_wspr().is_empty()) {
        app.wait(0.5);
        tries += 1;
        assert!(tries < 200);
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    let question = asked.join().unwrap().remove(0);
    assert!(
        question.contains("tx_sign%20%3D%20%27Q1ABC%27"),
        "{question}"
    );
    let state = app.call("beacons", json!({}));
    let heard = &state["who_heard_my_wspr"]["heard_by"][0];
    assert_eq!(
        (&heard["call"], &heard["snr_db"]),
        (&json!("W1XYZ"), &json!(-21))
    );
    let ways = app.look(|s| s.my_wspr_ways());
    assert_eq!((ways.len(), ways[0].1), (1, 4));
    // Off again, nothing is shown any more.
    app.call("set", json!({"values": {ASK: false}}));
    assert!(app.look(|s| s.my_wspr_ways().is_empty()));
}
