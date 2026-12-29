// SPDX-License-Identifier: MPL-2.0

//! The band maps, the overview and the console of the DX cluster in the whole app, with a made-up node.

use std::sync::mpsc::Receiver;

use gpui::{Modifiers, MouseButton, TestAppContext, point, px};
use serde_json::{Value, json};

use super::spots::{connected, hears, known, node, waits};
use super::{Device, Running};
use crate::cluster::console::{ANNOUNCE, ANNOUNCEMENTS, CONSOLE, SUN, VIEW, VIEWS, WORLD};
use crate::cluster::{LINE, maps};
use crate::station::{Screen, date_at, now};
use crate::tablet::quick_log;
use crate::words::tests;

const NEWS: &str = "DX de Q2XYZ:     14025.0  Q0ABC        CW\r\n\
    DX de Q4XYZ-#:   14025.1  Q0ABC        CW 21 dB 25 WPM CQ\r\n\
    DX de Q2XYZ:     14195.0  DL0XYZ       SSB\r\n\
    To ALL de Q2XYZ: Net on 3650 tonight\r\n\
    WWV de Q2XYZ <18Z> :   SFI=88, A=5, K=1, No Storms -> No Storms\r\n\
    WCY de DK0WCY-1 <18> : K=2 expK=3 A=8 R=45 SFI=112 SA=qui GMF=qui Au=no\r\n";

fn with_news(cx: &mut TestAppContext, device: Device) -> (Running, Receiver<String>) {
    let (address, heard) = node(NEWS);
    let mut app = Running::start(cx, device);
    let values = json!({
        "Callsign": "Q0ABC", "Cluster address": address, "DX cluster": true, "Skimmer spots": true,
    });
    app.call("set", json!({"values": values}));
    waits(&mut app, "the news", |app| {
        app.look(|s| (s.cluster.bulletins.len() == 3).then_some(()))
    });
    (app, heard)
}

fn tuned(app: &mut Running) -> f64 {
    app.look(|s| s.receivers[s.selected_on(Screen::Receive)].frequency)
}

/// The callsigns on a map.
fn on_map(app: &mut Running, map: usize) -> Vec<String> {
    app.look(|s| s.calls_on_map(map))
}

#[gpui::test]
fn there_are_up_to_ten_maps_and_they_are_kept(cx: &mut TestAppContext) {
    let (mut app, _heard) = connected(cx, Device::Computer);
    known(&mut app, 3);
    let state = app.call("spots", json!({"action": "maps"}));
    assert_eq!(state["maps"][0]["map_band"], "As the list");
    let second = json!({
        "action": "add_map", "map_band": "40 m", "map_filter": "Voice", "map_age": "No limit", "from_hz": 7.1e6, "to_hz": 7.2e6,
    });
    let state = app.call("spots", second);
    let map = &state["maps"][1];
    assert_eq!(
        (&map["shows"], &map["map_filter"]),
        (&json!("40 m"), &json!("Voice"))
    );
    assert_eq!(
        (&map["from_hz"], &map["to_hz"]),
        (&json!(7.1e6), &json!(7.2e6))
    );
    assert_eq!(on_map(&mut app, 1), ["Q5ABC"]);
    let given = json!({"action": "change_map", "map": 2, "map_filter": "CW"});
    app.call("spots", given);
    assert!(on_map(&mut app, 1).is_empty());
    // The first one goes along with the list.
    app.call("spots", json!({"band": "20 m"}));
    assert_eq!(on_map(&mut app, 0).len(), 2);
    app.call("spots", json!({"mode": "CW"}));
    assert_eq!(on_map(&mut app, 0), ["Q1DX"]);
    app.call("spots", json!({"mode": "All"}));

    // One in a window of its own is not in the screen any more.
    app.call("show", json!({"screen": "DX spots"}));
    app.call("window", json!({"window": "band map 2", "action": "out"}));
    assert_eq!(app.look(|s| s.maps_here(2)), [0]);
    app.call("window", json!({"window": "band map", "action": "out"}));
    assert!(app.look(|s| s.maps_here(2)).is_empty());
    app.wait(0.2);
    app.call("window", json!({"window": "band map 2", "action": "back"}));
    app.call("window", json!({"window": "band map", "action": "back"}));

    let mut app = app.start_again(cx);
    let state = app.call("spots", json!({"action": "maps"}));
    assert_eq!(state["maps"][1]["map_filter"], "CW");
    assert_eq!(state["maps"][1]["from_hz"], json!(7.1e6));
    for _ in 2..maps::MOST {
        app.call("spots", json!({"action": "add_map"}));
    }
    assert!(app.try_call("spots", json!({"action": "add_map"})).is_err());
    let wrong = json!({"action": "change_map", "map": 2, "map_band": "41 m"});
    assert!(app.try_call("spots", wrong).is_err());
    for _ in 1..maps::MOST {
        app.call("spots", json!({"action": "remove_map", "map": 2}));
    }
    assert!(
        app.try_call("spots", json!({"action": "remove_map"}))
            .is_err()
    );
}

#[gpui::test]
fn a_window_moves_along_when_a_map_is_removed(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.call("set", json!({"values": {VIEW: "Table"}}));
    for band in ["40 m", "15 m"] {
        app.call("spots", json!({"action": "add_map", "map_band": band}));
    }
    app.call("window", json!({"window": "band map 3", "action": "out"}));
    app.call("spots", json!({"action": "remove_map", "map": 2}));
    app.wait(0.3);
    let windows = app.look(|s| s.config.windows.keys().cloned().collect::<Vec<_>>());
    assert_eq!(windows, ["band map 2"]);
    assert_eq!(app.look(|s| s.map_title(1)), "15 m");
}

#[gpui::test]
fn several_maps_stand_beside_each_other(cx: &mut TestAppContext) {
    for device in [Device::Computer, Device::IpadUpright] {
        let mut app = Running::start(cx, device);
        app.call("set", json!({"values": {VIEW: "Table"}}));
        for band in ["40 m", "15 m"] {
            app.call("spots", json!({"action": "add_map", "map_band": band}));
        }
        app.call("set", json!({"values": {"Band maps side by side": "2"}}));
        app.call("show", json!({"screen": "DX spots"}));
        app.look(|s| s.cluster.maps.front = 0);
        app.wait(0.2);
        let (one, two) = app.look(|s| (s.cluster.maps.bounds_of(0), s.cluster.maps.bounds_of(1)));
        assert!(one.right() <= two.left() && two.size.height > px(300.0));
        assert_eq!(one.top(), two.top(), "{device:?}");
        // The names above bring the others to the front.
        app.look(|s| s.cluster.maps.front = 2);
        assert_eq!(app.look(|s| s.maps_here(2)), [1, 2]);
    }
}

#[gpui::test]
fn a_part_of_the_scale_is_chosen_by_dragging(cx: &mut TestAppContext) {
    let (mut app, _heard) = connected(cx, Device::Computer);
    known(&mut app, 3);
    app.call("spots", json!({"band": "20 m"}));
    app.call("show", json!({"screen": "DX spots"}));
    app.wait(0.2);
    let before = tuned(&mut app);
    let bounds = app.look(|s| s.cluster.maps.bounds());
    let at = |part: f32| {
        point(
            bounds.left() + px(30.0),
            bounds.top() + bounds.size.height * part,
        )
    };
    let none = Modifiers::default();
    app.cx.simulate_mouse_down(at(0.2), MouseButton::Left, none);
    app.cx.simulate_mouse_move(at(0.4), MouseButton::Left, none);
    app.wait(0.05);
    app.cx.simulate_mouse_up(at(0.4), MouseButton::Left, none);
    app.wait(0.1);
    let (low, high) = app.look(|s| s.part_of_map(0));
    assert!(
        (low - 14.07e6).abs() < 2e3 && (high - 14.14e6).abs() < 2e3,
        "{low} {high}"
    );
    // That was no wish to listen there.
    assert_eq!(tuned(&mut app), before);
    app.cx.simulate_click(at(0.5), none);
    app.wait(0.1);
    assert!((tuned(&mut app) - 14.105e6).abs() < 1e3);
    // The part belongs to its band.
    app.call("spots", json!({"band": "40 m"}));
    assert_eq!(app.look(|s| s.part_of_map(0)), (7.0e6, 7.3e6));
    app.call("spots", json!({"band": "20 m"}));
    app.look(|s| s.pan_map(0, 100.0));
    assert_eq!(app.look(|s| s.part_of_map(0)).1, 14.35e6);
    app.look(|s| s.show_part(0, None));
    assert_eq!(app.look(|s| s.part_of_map(0)), (14.0e6, 14.35e6));
}

#[gpui::test]
fn keys_go_from_spot_to_spot(cx: &mut TestAppContext) {
    let (mut app, _heard) = connected(cx, Device::Computer);
    app.call("set", json!({"values": {"Skimmer spots": true}}));
    known(&mut app, 4);
    let contact = json!({"call": "Q9SKM", "frequency_hz": 14.03e6, "mode": "CW"});
    app.call("log_contact", contact);
    app.call("show", json!({"screen": "DX spots"}));
    app.call("spots", json!({"action": "tune", "call": "Q1DX"}));
    app.wait(4.0);
    let press = |app: &mut Running, keys: &str| {
        app.cx.simulate_keystrokes(keys);
        app.wait(0.1);
        tuned(app)
    };
    assert_eq!(press(&mut app, "alt-up"), 14.03e6);
    assert_eq!(press(&mut app, "alt-up"), 14.195e6);
    // There is no other one above.
    assert_eq!(press(&mut app, "alt-up"), 14.195e6);
    assert_eq!(press(&mut app, "alt-down"), 14.03e6);
    app.call("show", json!({"screen": "Receive"}));
    // The one that is in the logbook is left out.
    assert_eq!(press(&mut app, "alt-down"), 14.025e6);
    assert_eq!(press(&mut app, "alt-shift-up"), 14.195e6);
    assert_eq!(press(&mut app, "alt-shift-down"), 14.025e6);
    // While something is typed the keys belong to that.
    app.look(|s| s.edit(quick_log::LINE));
    assert_eq!(press(&mut app, "alt-up"), 14.025e6);
    app.look(|s| s.editing = None);
    // On other screens they do what they did.
    app.call("show", json!({"screen": "Propagation"}));
    assert_ne!(press(&mut app, "alt-up"), 14.03e6);
    app.call("spots", json!({"action": "tune", "call": "Q1DX"}));
    let state = app.call("spots", json!({"action": "next"}));
    assert_eq!(state["frequency_hz"], json!(14.03e6));
    app.call("spots", json!({"action": "previous_new"}));
    assert_eq!(tuned(&mut app), 14.025e6);
}

#[gpui::test]
fn without_a_radio_one_still_goes_on(cx: &mut TestAppContext) {
    let (mut app, _heard) = connected(cx, Device::Computer);
    known(&mut app, 3);
    app.look(|s| {
        while !s.receivers.is_empty() {
            s.close_receiver(0);
        }
    });
    app.call("spots", json!({"band": "20 m"}));
    let line = |app: &mut Running| app.look(|s| s.text(quick_log::LINE).trim().to_string());
    app.call("spots", json!({"action": "next"}));
    assert_eq!(line(&mut app), "Q1DX");
    app.call("spots", json!({"action": "next"}));
    assert_eq!(line(&mut app), "Q3ABC");
    app.call("spots", json!({"action": "previous"}));
    assert_eq!(line(&mut app), "Q1DX");
}

#[gpui::test]
fn the_callsign_at_the_frequency_is_offered(cx: &mut TestAppContext) {
    for device in [Device::Computer, Device::Ipad, Device::Iphone] {
        let (mut app, _heard) = connected(cx, device);
        known(&mut app, 3);
        app.call("show", json!({"screen": "Receive"}));
        let stand = |app: &mut Running, hz: f64| {
            app.call("receiver", json!({"frequency_hz": hz}));
            app.look(|s| s.spot_here().map(|s| s.call.clone()))
        };
        assert_eq!(stand(&mut app, 14.0251e6).as_deref(), Some("Q1DX"));
        assert_eq!(stand(&mut app, 14.0255e6), None);
        assert_eq!(stand(&mut app, 14.1958e6).as_deref(), Some("Q3ABC"));
        // It is only offered.
        let field = match device {
            Device::Iphone => "Call",
            _ => quick_log::LINE,
        };
        assert_eq!(app.look(|s| s.text(field).to_string()), "");
        app.listen();
        let offered = app.heard().iter().any(|n| n.name.starts_with("Q3ABC here"));
        assert!(offered, "{device:?}");
        app.call("spots", json!({"action": "fill"}));
        assert_eq!(app.look(|s| s.text(field).trim().to_string()), "Q3ABC");
        app.look(|s| s.texts.insert(field, "Q7ABC".into()));
        assert!(app.try_call("spots", json!({"action": "fill"})).is_err());
        assert_eq!(app.look(|s| s.text(field).to_string()), "Q7ABC");
    }
}

#[gpui::test]
fn own_contacts_stay_on_the_map(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let contact = |call: &str, days: f64| json!({"call": call, "frequency_hz": 14.2e6, "mode": "SSB", "date": date_at(now() - days * 86_400.0), "time": "00:00"});
    let mut new = contact("Q1NEW", 0.0);
    // Without a time it is now.
    for name in ["date", "time"] {
        new.as_object_mut().unwrap().remove(name);
    }
    app.call("log_contact", new);
    app.call("log_contact", contact("Q1OLD", 3.0));
    app.call("spots", json!({"band": "20 m"}));
    assert!(on_map(&mut app, 0).is_empty());
    app.call(
        "set",
        json!({"values": {"My contacts on the band map": true}}),
    );
    assert_eq!(on_map(&mut app, 0), ["Q1NEW"]);
    app.call("show", json!({"screen": "DX spots"}));
    app.wait(0.2);
}

#[gpui::test]
fn the_overview_says_what_is_going_on(cx: &mut TestAppContext) {
    let (mut app, _heard) = with_news(cx, Device::Computer);
    let state = app.call("spots", json!({"action": "overview"}));
    let bands = state["bands_last_hour"].as_array().unwrap();
    let of = |name: &str| bands.iter().find(|b| b["band"] == name).unwrap()["spots"].clone();
    assert_eq!((of("20 m"), of("40 m")), (json!(2), json!(0)));
    let news = state["bulletins"].as_array().unwrap();
    let kind = |name: &str| news.iter().find(|b| b["kind"] == name).unwrap();
    assert_eq!(kind("WWV")["sfi"], 88);
    assert_eq!(kind("WCY")["sunspots"], 45);
    assert_eq!(kind("Announcement")["text"], "Net on 3650 tonight");
    // The skimmer heard the user, without PSK Reporter.
    assert_eq!(state["who_hears_me"][0]["receiver"], "Q4XYZ-#");
    let latest = app.look(|s| s.latest_news());
    let sun = latest.iter().find(|n| n.0 == "WWV").unwrap();
    assert!(sun.1.contains("SFI 88  A 5  K 1  No Storms"), "{sun:?}");

    // A press on a bar chooses the band, and another one all of them.
    let twenty = app.look(|s| s.action().into_iter().find(|b| b.1 > 0).unwrap().0);
    app.look(|s| s.choose_band(twenty));
    assert_eq!(app.look(|s| s.option("Spot band")), "20 m");
    app.look(|s| s.choose_band(twenty));
    assert_eq!(app.look(|s| s.option("Spot band")), "All");

    // Only of one of them the country is known, by its callsign.
    let map = app.look(|s| s.spots_on_map());
    let germany = map.iter().find(|m| m.1.call == "DL0XYZ").unwrap();
    assert!((45.0..56.0).contains(&germany.0.0) && (5.0..16.0).contains(&germany.0.1));
    assert!(map.iter().all(|m| m.1.call != "Q0ABC"));
}

#[gpui::test]
fn a_locator_is_better_than_the_middle_of_a_country(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let map = app.look(|s| {
        let spot = perfect_sdr_cluster::Spot {
            call: "DL0XYZ".into(),
            frequency: 14.2e6,
            time: now(),
            grid: "KN41".into(),
            ..Default::default()
        };
        s.cluster.spots.add(spot, now());
        s.spots_on_map()
    });
    assert!((map[0].0.0 - 41.5).abs() < 0.6 && (map[0].0.1 - 29.0).abs() < 1.1);
}

#[gpui::test]
fn the_console_shows_and_sends_everything(cx: &mut TestAppContext) {
    for device in [Device::Computer, Device::Iphone] {
        let (mut app, heard) = with_news(cx, device);
        app.call("show", json!({"screen": "DX spots"}));
        app.call("set", json!({"values": {VIEW: CONSOLE}}));
        app.wait(0.3);
        app.listen();
        let state = app.call("spots", json!({"action": "console"}));
        let lines = state["lines"].as_array().unwrap();
        assert!(
            lines.iter().any(|l| l == "Hello, this is Q0NODE"),
            "{state}"
        );
        app.look(|s| {
            s.texts.insert(LINE, "sh/dx 20".into());
            s.send_typed_line();
        });
        hears(&heard, "sh/dx 20");
        app.call("spots", json!({"action": "console", "line": "sh/wwv 5"}));
        hears(&heard, "sh/wwv 5");
        // The line stays open for the next command, and the arrows bring back the earlier ones.
        assert_eq!(app.look(|s| s.editing), Some(LINE));
        let mut press = |key: &str| {
            app.cx.simulate_keystrokes(key);
            app.look(|s| s.text(LINE).to_string())
        };
        assert_eq!(press("up"), "sh/wwv 5");
        assert_eq!(press("up"), "sh/dx 20");
        assert_eq!(press("up"), "sh/dx 20");
        assert_eq!(press("down"), "sh/wwv 5");
        assert_eq!(press("down"), "");
        assert!(
            app.try_call("spots", json!({"action": "console", "node": "nobody:1"}))
                .is_err()
        );
    }
}

#[gpui::test]
fn an_announcement_to_everybody_is_asked_for_twice(cx: &mut TestAppContext) {
    let (mut app, heard) = with_news(cx, Device::Ipad);
    app.call("show", json!({"screen": "DX spots"}));
    app.call("set", json!({"values": {VIEW: ANNOUNCEMENTS}}));
    app.listen();
    let press = |app: &mut Running, name: &str| {
        app.wait(0.1);
        let there = app.heard().into_iter().any(|n| n.name == name);
        assert!(there, "{name}");
    };
    app.look(|s| s.texts.insert(ANNOUNCE, "Net on 3650".into()));
    press(&mut app, "Send to this node");
    app.look(|s| s.announce_typed(false));
    hears(&heard, "announce Net on 3650");
    assert_eq!(app.look(|s| s.text(ANNOUNCE).to_string()), "");
    app.look(|s| {
        s.texts.insert(ANNOUNCE, "Big net".into());
        s.cluster.console.sure = true;
    });
    press(&mut app, "Cancel");
    app.look(|s| s.announce_typed(true));
    hears(&heard, "announce full Big net");
    let given = json!({"action": "announce", "comment": "Hello"});
    app.call("spots", given);
    hears(&heard, "announce Hello");
}

#[gpui::test]
fn a_map_knows_the_frequencies_of_the_transceiver(cx: &mut TestAppContext) {
    let (mut app, _told) = super::transceiver::connected(cx);
    app.until("the second frequency", |_| true);
    let (first, second, split) = waits(&mut app, "the frequencies", |app| {
        app.look(|s| s.rig_places().filter(|p| p.1.is_some()))
    });
    assert_eq!((first, second, split), (7.1e6, Some(7.15e6), false));
    // With one receiver only, the second one is that of the transceiver.
    app.look(|s| {
        while s.receivers.len() > 1 {
            s.close_receiver(0);
        }
    });
    let given = json!({"action": "add_map", "map_band": "Second receiver"});
    let state = app.call("spots", given);
    assert_eq!(state["maps"][1]["shows"], "40 m");
    assert_eq!(app.look(|s| s.map_title(1)), "40 m (R2)");
    app.call("show", json!({"screen": "DX spots"}));
    app.wait(0.2);
}

/// Every view and the choices for a map on every device, in three languages.
#[gpui::test]
fn every_view_can_be_pressed(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let (mut app, _heard) = with_news(cx, device);
        app.call("spots", json!({"action": "add_map"}));
        for view in VIEWS {
            app.press(67, |s| {
                s.show(Screen::Spots);
                s.dialog = None;
                s.set_option(VIEW, view);
                s.cluster.maps.open = Some(0);
            });
        }
        for map in [true, false] {
            app.press(83, |s| {
                s.show(Screen::Spots);
                s.dialog = None;
                s.set_option(VIEW, SUN);
                s.cluster.maps.open = map.then_some(0);
            });
        }
    }
}

#[gpui::test]
fn the_views_speak_other_languages(cx: &mut TestAppContext) {
    for language in ["Deutsch", "Türkçe"] {
        for device in [Device::Computer, Device::Iphone] {
            let (mut app, _heard) = with_news(cx, device);
            app.call("spots", json!({"action": "add_map"}));
            let values = json!({
                "Language": language, "Show info buttons": true, "Show who hears me": true, "My contacts on the band map": true,
            });
            app.call("set", json!({"values": values}));
            app.call("show", json!({"screen": "DX spots"}));
            app.call("receiver", json!({"frequency_hz": 14.1951e6}));
            app.listen();
            tests::missed();
            for view in VIEWS {
                app.call("set", json!({"values": {VIEW: view}}));
                app.look(|s| s.cluster.console.sure = view == ANNOUNCEMENTS);
                app.look(|s| s.texts.insert(ANNOUNCE, "Q".into()));
                app.wait(0.1);
            }
            app.call("show", json!({"screen": "Receive"}));
            for open in [None, Some(0)] {
                app.look(|s| {
                    s.cluster.maps.open = open;
                    s.open_map_page();
                });
                app.wait(0.1);
            }
            let words = |t: &String| {
                let small = |w: &&str| w.len() > 3 && w.chars().all(|c| c.is_ascii_lowercase());
                t.split(' ').filter(small).count()
            };
            let mut missed = app.look(|_| tests::missed());
            missed.retain(|t| words(t) > 0 && !t.starts_with("DX cluster"));
            assert!(missed.is_empty(), "{language}, {device:?}: {missed:#?}");
        }
    }
}

/// Drawing three maps and the overview must stay quick when a contest fills the list.
#[gpui::test]
fn ten_thousand_spots_are_drawn_quickly(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.call("set", json!({"values": {VIEW: "Table"}}));
    for band in ["40 m", "15 m"] {
        app.call("spots", json!({"action": "add_map", "map_band": band}));
    }
    app.look(|s| {
        let now = now();
        for i in 0..10_000 {
            let low = [14.0e6, 7.0e6, 21.0e6][i % 3];
            let spot = perfect_sdr_cluster::Spot {
                call: format!("Q{}{}X", i % 10, i),
                frequency: low + (i % 1900) as f64 * 100.0,
                mode: "CW".into(),
                time: now - i as f64 / 10.0,
                ..Default::default()
            };
            s.cluster.spots.add(spot, now);
        }
        s.show(Screen::Spots);
        s.set_option(maps::BESIDE, "3");
    });
    app.wait(0.3);
    let start = std::time::Instant::now();
    for _ in 0..20 {
        for map in 0..3 {
            on_map(&mut app, map);
        }
    }
    let each = start.elapsed() / 60;
    eprintln!("one map takes {each:?}");
    assert!(each.as_millis() < 60, "{each:?}");
}

#[gpui::test]
fn what_is_wrong_is_said(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    for given in [
        json!({"action": "announce", "comment": "Hello"}),
        json!({"action": "announce"}),
        json!({"action": "fill"}),
        json!({"action": "remove_map", "map": 1}),
        json!({"action": "change_map", "map": 9}),
        json!({"action": "console", "line": "help"}),
    ] {
        assert!(app.try_call("spots", given.clone()).is_err(), "{given}");
    }
    let empty: Value = app.call("spots", json!({"action": "console"}));
    assert_eq!(empty["lines"], json!([]));
}

#[gpui::test]
fn the_world_shows_where_everybody_is(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = Running::start(cx, device);
        app.call(
            "set",
            json!({"values": {"Grid locator": "KN41", VIEW: WORLD, "Spots to look for": "Everything"}}),
        );
        app.look(|s| {
            for (call, grid) in [("Q1ABC", "JO62"), ("Q2XYZ", "PM95"), ("Q3DEF", "")] {
                let spot = perfect_sdr_cluster::Spot {
                    call: call.into(),
                    grid: grid.into(),
                    frequency: 14.2e6,
                    time: now(),
                    ..Default::default()
                };
                s.cluster.spots.add(spot, now());
            }
        });
        app.call("show", json!({"screen": "DX spots"}));
        app.wait(0.3);
        let drawn = app.look(|s| s.cluster.list.on_map.clone());
        let mut calls: Vec<_> = drawn.iter().map(|d| d.0.as_str()).collect();
        calls.sort();
        // Nobody knows where the third one is.
        assert_eq!(calls, ["Q1ABC", "Q2XYZ"], "{device:?}");
        app.look(|s| s.cluster.list.chosen = drawn.first().cloned());
        app.wait(0.3);
        // The map is moved like all others.
        assert!(!app.look(|s| s.is_globe_moved()));
        app.look(|s| s.zoom_globe(true));
        assert!(app.look(|s| s.is_globe_moved()), "{device:?}");
        app.wait(0.2);
    }
}
