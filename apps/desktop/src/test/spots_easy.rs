// SPDX-License-Identifier: MPL-2.0

//! The DX spots screen as somebody sees it who does not know DX: the first look, what one looks for, and what to do
//! with a station.

use gpui::TestAppContext;
use perfect_sdr_cluster::{Spot, read_line};
use serde_json::json;

use super::{Device, Running};
use crate::cluster::console::{BAND_MAP, VIEW, WORLD};
use crate::cluster::easy::{self, AIM, BEST, EVERYTHING, NEW, PARKS};
use crate::cluster::{POTA, SWITCH, WEB, WWFF};
use crate::phone::Page;
use crate::station::{Screen, Station, now};
use crate::tablet::Sheet;
use crate::windows::Module;
use crate::words::tests;

/// One was heard nearby, one a little further away, one on the other side of the world. The callsigns of those who
/// heard them are real prefixes, because their country says where they are.
const SOME: [&str; 4] = [
    "TA1XYZ: 14025.0 Q1DX CW up 2",
    "JA1XYZ: 14195.0 Q3ABC SSB",
    "DL1XYZ: 7150.0 Q5ABC SSB POTA DE-0001",
    "JA1XYZ: 14074.0 Q7ABC FT8",
];

fn spot(text: &str) -> Spot {
    read_line(&format!("DX de {text}"), now()).unwrap()
}

fn put(s: &mut Station) {
    for (i, text) in SOME.iter().enumerate() {
        let time = now() - (SOME.len() - i) as f64;
        let spot = Spot { time, ..spot(text) };
        s.cluster.spots.add(spot, now());
    }
}

/// At home near Istanbul, with these spots, on the screen as it is at first.
fn open(cx: &mut TestAppContext, device: Device) -> Running {
    let mut app = Running::start(cx, device);
    let values = json!({"Callsign": "Q0ABC", "Grid locator": "KN41"});
    app.call("set", json!({"values": values}));
    // The place of the station is taken over a moment later.
    app.wait(1.5);
    app.look(put);
    app.call("show", json!({"screen": "DX spots"}));
    app.wait(0.2);
    app
}

fn calls(app: &mut Running) -> Vec<String> {
    app.look(|s| s.spot_rows().iter().map(|r| r.spot.call.clone()).collect())
}

#[gpui::test]
fn the_first_look_explains_and_begins(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = Running::start(cx, device);
        app.call("show", json!({"screen": "DX spots"}));
        app.wait(0.2);
        assert!(app.look(|s| s.is_new_to_spots()), "{device:?}");
        app.listen();
        let names: Vec<_> = app.heard().into_iter().map(|n| n.name).collect();
        let begin = "Show me who is on the air";
        assert!(names.iter().any(|n| n == begin), "{device:?}: {names:?}");
        match device {
            Device::Iphone | Device::IphoneOnItsSide => app.look(|s| s.begin_spots()),
            _ => {
                app.tab_to(begin);
                app.tap("enter");
            }
        }
        app.wait(0.2);
        let on = app.look(|s| [WEB, POTA, WWFF, SWITCH].map(|n| s.is_on(n)));
        // The cluster would sign in with the callsign, so it stays a choice.
        assert_eq!(on, [true, true, true, false], "{device:?}");
        assert!(!app.look(|s| s.is_new_to_spots()));
        assert_eq!(app.look(|s| s.spot_sources_words()), "3 sources on");
        // Whoever chose another view is not new either.
        app.look(|s| {
            for name in easy::HARMLESS {
                s.toggle(name);
            }
            assert!(s.is_new_to_spots());
            s.set_option(VIEW, WORLD);
            assert!(!s.is_new_to_spots());
        });
    }
}

#[gpui::test]
fn the_example_is_separate_from_the_list_and_its_preferences(cx: &mut TestAppContext) {
    for device in [Device::Computer, Device::Ipad] {
        let mut app = Running::start(cx, device);
        app.call("show", json!({"screen": "DX spots"}));
        app.wait(0.2);
        app.listen();
        let example = |app: &mut Running| {
            app.heard()
                .iter()
                .any(|n| n.name == "Example spot" || n.value == "Example spot")
        };
        assert!(example(&mut app));
        app.tab_to(PARKS);
        app.tap("enter");
        assert_eq!(app.look(|s| s.spot_aim()), PARKS);
        assert!(app.look(|s| s.is_new_to_spots()));
        assert!(calls(&mut app).is_empty());

        app.look(put);
        app.wait(0.2);
        assert!(!example(&mut app));
        assert_eq!(calls(&mut app), ["Q5ABC"]);
        assert!(!app.look(|s| s.has_spot_source()));
    }
}

#[gpui::test]
fn the_nearest_listener_comes_first(cx: &mut TestAppContext) {
    let mut app = open(cx, Device::Computer);
    assert_eq!(app.look(|s| s.spot_aim()), BEST);
    // Japan is too far away to say anything about the own antenna.
    assert_eq!(calls(&mut app), ["Q1DX", "Q5ABC"]);
    let near: Vec<f64> = app.look(|s| s.spot_rows().iter().filter_map(|r| r.near).collect());
    assert!(
        near[0] < 800.0 && near[1] > near[0] && near[1] < 2500.0,
        "{near:?}"
    );
    assert!(easy::chance(Some(near[0])) > easy::chance(Some(9000.0)));
    assert_eq!(app.look(|s| s.aim_words()), "Nearest listener first");
    app.call("set", json!({"values": {AIM: PARKS}}));
    assert_eq!(calls(&mut app), ["Q5ABC"]);
    app.call("set", json!({"values": {AIM: NEW}}));
    assert_eq!(calls(&mut app).len(), 4);
    app.call(
        "log_contact",
        json!({"call": "Q1DX", "frequency_hz": 14.025e6, "mode": "CW"}),
    );
    app.wait(0.3);
    assert!(!calls(&mut app).contains(&"Q1DX".to_string()));
    assert_eq!(app.look(|s| s.spot_aim()), NEW);
    app.call("set", json!({"values": {AIM: EVERYTHING}}));
    assert_eq!(calls(&mut app).len(), 4);
    // Other programs get the whole list, whatever the person looks for.
    app.call("set", json!({"values": {AIM: BEST}}));
    assert_eq!(
        app.call("spots", json!({}))["spots"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    // Without a place of one's own nobody is near, so nobody is left out, and the screen says what is missing.
    app.call("set", json!({"values": {"Grid locator": ""}}));
    app.wait(1.5);
    assert_eq!(calls(&mut app).len(), 4);
    assert!(app.look(|s| s.aim_words()).contains("locator"));
    assert!(
        app.try_call("set", json!({"values": {AIM: "Nothing"}}))
            .is_err()
    );
}

#[gpui::test]
fn a_station_is_said_in_plain_words(cx: &mut TestAppContext) {
    let mut app = open(cx, Device::Computer);
    let known = app.look(|s| {
        let row = s.row_of(&s.cluster.spots.of("Q1DX")[0].clone());
        let known = s.known_about(&row, now());
        let heard = s.spot_heard_words(&row);
        let all: Vec<_> = known.into_iter().map(|k| k.words).collect();
        (
            all,
            heard,
            s.near_words(&row, now()),
            easy::note_words(&row.spot),
        )
    });
    assert_eq!(known.0[0], "Morse code on 20 m, 14.0250 MHz");
    assert!(
        known.0.contains(&"Listens 2 kHz higher".to_string()),
        "{known:?}"
    );
    assert_eq!(known.1, "Heard in Asiatic Turkey");
    assert!(known.2.contains("km from you"), "{known:?}");
    assert_eq!(known.3, "Listens 2 kHz higher");
    let park = app.look(|s| easy::note_words(s.cluster.spots.of("Q5ABC")[0]));
    assert_eq!(park, "From a park");
    // With nothing in the logbook nothing is called new.
    let mark = |app: &mut Running| {
        app.look(|s| {
            let row = s.row_of(&s.cluster.spots.of("Q1DX")[0].clone());
            s.mark_words(&row).map(|m| m.0)
        })
    };
    assert_eq!(mark(&mut app), None);
    app.call(
        "log_contact",
        json!({"call": "Q1DX", "frequency_hz": 14.025e6, "mode": "CW"}),
    );
    app.wait(0.3);
    assert_eq!(mark(&mut app), Some("In your logbook"));
}

#[gpui::test]
fn the_chosen_station_says_what_to_do(cx: &mut TestAppContext) {
    for device in [Device::Computer, Device::Ipad, Device::IpadUpright] {
        let mut app = open(cx, device);
        app.listen();
        // Nobody is chosen yet, so the card says what it is for.
        assert!(app.look(|s| s.chosen_row().is_none()));
        app.look(|s| s.choose_spot(&spot(SOME[0])));
        app.wait(0.2);
        let names: Vec<_> = app.heard().into_iter().map(|n| n.name).collect();
        for step in ["What do I say?", "Log it", "Look up", "Tell others"] {
            assert!(
                names.iter().any(|n| n == step),
                "{device:?}: {step} in {names:?}"
            );
        }
        assert!(!app.look(|s| s.is_tuned_to(&spot(SOME[0]))));
        app.tab_to("Listen to Q1DX");
        app.tap("enter");
        app.wait(0.3);
        assert!(app.look(|s| s.is_tuned_to(&spot(SOME[0]))), "{device:?}");
        assert_eq!(app.look(|s| s.screen), Screen::Spots);
        app.tab_to("What do I say?");
        app.tap("enter");
        app.wait(0.2);
        // The guide is a window of its own on a computer and a screen on an iPad.
        let guide = app.look(|s| s.is_out(Module::Guide) || s.screen == Screen::Guide);
        assert!(guide, "{device:?}");
        app.look(|s| s.show(Screen::Spots));
        app.wait(0.2);
        // What a computer reads is answered on the Digital screen.
        app.look(|s| {
            s.set_option(AIM, EVERYTHING);
            s.choose_spot(&spot(SOME[3]));
        });
        app.wait(0.2);
        app.tab_to("Open Digital");
        app.tap("enter");
        app.wait(0.3);
        assert_ne!(app.look(|s| s.screen), Screen::Spots, "{device:?}");
    }
}

#[gpui::test]
fn a_phone_lists_stations_and_opens_one(cx: &mut TestAppContext) {
    let mut app = open(cx, Device::Iphone);
    app.listen();
    let names: Vec<_> = app.heard().into_iter().map(|n| n.name).collect();
    for name in [BEST, NEW, PARKS, EVERYTHING] {
        assert!(
            names.iter().any(|n| n.starts_with(name)),
            "{name} in {names:?}"
        );
    }
    assert!(names.iter().any(|n| n.contains("Q1DX")), "{names:?}");
    assert!(!names.iter().any(|n| n.contains("Q3ABC")), "{names:?}");
    app.look(|s| {
        s.choose_spot(&spot(SOME[0]));
        s.open_page(Page::Spot);
    });
    app.wait(0.2);
    let names: Vec<_> = app.heard().into_iter().map(|n| n.name).collect();
    assert!(names.iter().any(|n| n == "What do I say?"), "{names:?}");
}

#[gpui::test]
fn everything_on_the_easy_screen_can_be_pressed(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = open(cx, device);
        app.press(61, |s| {
            s.show(Screen::Spots);
            s.dialog = None;
            s.choose_spot(&spot(SOME[0]));
        });
    }
    let mut app = open(cx, Device::Computer);
    app.call("set", json!({"values": {VIEW: BAND_MAP}}));
    app.press(61, |s| {
        s.show(Screen::Spots);
        s.dialog = None;
    });
}

#[gpui::test]
fn the_easy_screen_speaks_other_languages(cx: &mut TestAppContext) {
    const SAME: &[&str] = &["DX cluster", "Data provided by HamQTH.com"];
    let mut missing: Vec<String> = Vec::new();
    for language in ["Deutsch", "Türkçe"] {
        for device in [Device::Computer, Device::IpadUpright, Device::Iphone] {
            let mut app = Running::start(cx, device);
            let values = json!({"Language": language, "Show info buttons": true});
            app.call("set", json!({"values": values}));
            tests::missed();
            // First as somebody new sees it.
            app.call("show", json!({"screen": "DX spots"}));
            app.wait(0.2);
            let values = json!({"Callsign": "Q0ABC", "Grid locator": "KN41"});
            app.call("set", json!({"values": values}));
            app.look(put);
            app.call(
                "log_contact",
                json!({"call": "Q9ABC", "frequency_hz": 7.1e6, "mode": "SSB"}),
            );
            for chosen in [SOME[0], SOME[2], SOME[3]] {
                app.look(|s| {
                    s.set_option(AIM, EVERYTHING);
                    s.choose_spot(&spot(chosen));
                    s.open_page(Page::Spot);
                });
                app.wait(0.2);
            }
            let sheets = [
                Sheet::SpotSources,
                Sheet::SpotShow,
                Sheet::SpotBells,
                Sheet::SpotMore,
            ];
            for sheet in sheets {
                app.look(|s| s.tablet.open(sheet));
                app.wait(0.2);
            }
            app.look(|s| {
                s.tablet.sheet = None;
                s.open_page(Page::SpotOptions);
            });
            app.wait(0.2);
            for aim in [BEST, NEW, PARKS] {
                app.look(|s| {
                    s.open_page(Page::Home);
                    s.cluster.spots.clear();
                    s.set_option(AIM, aim);
                    crate::words::t(s.why_no_easy_spots());
                    crate::words::t(s.aim_words());
                });
                app.wait(0.2);
            }
            app.look(|_| {
                for (name, text) in easy::HELP {
                    crate::words::t(*name);
                    crate::words::t(*text);
                }
            });
            let mut missed = app.look(|_| tests::missed());
            // The same as in everywhere.rs: names are no words.
            let small = |w: &&str| w.len() > 3 && w.chars().all(|c| c.is_ascii_lowercase());
            missed.retain(|t| t.split(' ').any(|w| small(&w)));
            missed.retain(|t| !SAME.iter().any(|s| t.starts_with(s)));
            missing.extend(missed.into_iter().map(|m| format!("{language}: {m}")));
        }
    }
    missing.sort();
    missing.dedup();
    assert!(missing.is_empty(), "{missing:#?}");
}
