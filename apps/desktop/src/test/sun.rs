// SPDX-License-Identifier: MPL-2.0

//! The sun and the magnetic field: charts, clouds on the map, alarms and the line below the screens.

use gpui::TestAppContext;
use serde_json::json;

use super::{Device, Running};
use crate::propagation_data::File;
use crate::station::{Screen, now};
use crate::words::{self, tests};
use crate::{solar_layers, space_weather, sun_charts};

/// In Istanbul, with the view that has the charts.
fn start(cx: &mut TestAppContext, device: Device) -> Running {
    let mut app = Running::start(cx, device);
    let values = json!({"Grid locator": "KN41", "Propagation view": "Sun"});
    app.call("set", json!({"values": values}));
    app
}

#[gpui::test]
fn the_numbers_are_there_without_the_screen(cx: &mut TestAppContext) {
    let mut app = start(cx, Device::Computer);
    app.call("show", json!({"screen": "Receive"}));
    app.wait(1.0);
    let sun = app.look(|s| s.solar_now());
    assert_eq!(
        (sun.flux, sun.spots, sun.a),
        (Some(88.0), Some(36.0), Some(5.0))
    );
    assert!(sun.k.is_some());
    let line = app.look(|s| s.solar_parts());
    assert_eq!(line[..2], ["SFI 88", "A 5"], "{line:?}");
    let sun = |p: &String| p.starts_with("Sunrise ") || p.starts_with("Sunset ");
    assert!(line.iter().any(sun), "{line:?}");
    // The large files wait until something shows them.
    let wanted = app.look(|s| s.wanted_files());
    assert_eq!(wanted, File::NOW);
    app.call("show", json!({"screen": "Propagation"}));
    app.wait(1.0);
    let wanted = app.look(|s| s.wanted_files());
    assert!(wanted.contains(&File::Xrays) && wanted.contains(&File::Cycle));
    assert!(!wanted.contains(&File::Aurora));
}

#[gpui::test]
fn the_line_leads_to_the_charts(cx: &mut TestAppContext) {
    for device in [Device::Computer, Device::Ipad, Device::IpadUpright] {
        let mut app = start(cx, device);
        app.call("set", json!({"values": {"Propagation view": "Map"}}));
        app.listen();
        for screen in ["Receive", "Logbook"] {
            app.call("show", json!({"screen": screen}));
            let has = app.heard().iter().any(|n| n.name.contains("SFI 88"));
            assert!(has, "{device:?} {screen}");
        }
        app.look(|s| s.show_the_sun());
        assert_eq!(app.look(|s| s.screen), Screen::Propagation);
        assert_eq!(app.look(|s| s.option("Propagation view")), "Sun");
        app.call("set", json!({"values": {"Solar line": false}}));
        app.call("show", json!({"screen": "Receive"}));
        assert!(!app.heard().iter().any(|n| n.name.contains("SFI 88")));
    }
}

#[gpui::test]
fn the_charts_are_drawn_on_every_device(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = start(cx, device);
        app.call("show", json!({"screen": "Propagation"}));
        app.look(|s| s.show_the_sun());
        app.wait(1.0);
        for span in sun_charts::SPANS {
            app.call("set", json!({"values": {"Solar cycle span": span}}));
        }
        for (_, switch) in sun_charts::ROWS {
            app.call("set", json!({"values": {switch: false}}));
        }
        app.look(|s| {
            assert_eq!(s.propagation.xrays().is_empty(), false, "{device:?}");
            assert!(s.propagation.cycle.len() > 3000);
            assert!(
                s.month_words()
                    .ends_with(": flux 88, sunspots 36, area 170, new regions 1")
            );
            assert!(
                s.flare_words().contains("last flare M2.0"),
                "{}",
                s.flare_words()
            );
            assert_eq!(s.wind_facts()[2].1, "3 nT south");
        });
    }
}

#[gpui::test]
fn the_charts_have_windows(cx: &mut TestAppContext) {
    let mut app = start(cx, Device::Computer);
    for window in ["sun, 30 days", "solar cycle"] {
        app.call("window", json!({"window": window, "action": "out"}));
        app.wait(0.5);
        assert!(app.look(|s| s.wanted_files().contains(&File::Cycle)));
        app.call("window", json!({"window": window, "action": "back"}));
    }
}

#[gpui::test]
fn the_clouds_come_with_their_switches(cx: &mut TestAppContext) {
    for device in [Device::Computer, Device::Ipad] {
        let mut app = start(cx, device);
        app.call("set", json!({"values": {"Propagation view": "Map"}}));
        app.call("show", json!({"screen": "Propagation"}));
        assert!(!app.look(|s| s.wanted_files().contains(&File::Aurora)));
        let on = json!({solar_layers::AURORA: true, solar_layers::ABSORPTION: true});
        app.call("set", json!({"values": on}));
        app.wait(1.0);
        app.look(|s| {
            let time = now();
            let aurora = s.propagation.aurora(time).unwrap();
            assert_eq!(aurora.at((65.0, 20.0)), 60.0);
            let weak = s.propagation.absorption(time).unwrap();
            assert_eq!((weak.at((0.0, 0.0)), weak.at((60.0, 0.0))), (12.0, 0.0));
        });
    }
}

/// Every alarm that is on goes off once.
#[gpui::test]
fn tells_of_an_open_band_and_a_blackout_once(cx: &mut TestAppContext) {
    let mut app = start(cx, Device::Computer);
    app.call("show", json!({"screen": "Receive"}));
    app.wait(1.0);
    let told = |app: &mut Running| app.look(|s| s.propagation.told.rung.clone());
    assert!(told(&mut app).is_empty());
    let on = json!({
        space_weather::OPENS: true, space_weather::BAND: "20 m", space_weather::BLACKOUT: true,
        space_weather::STORM: true, space_weather::AURORA: true,
    });
    app.call("set", json!({"values": on}));
    assert!(app.look(|s| s.wanted_files().contains(&File::Reports)));
    app.wait(2.0);
    let first = told(&mut app);
    assert_eq!(
        first
            .iter()
            .filter(|t| t.starts_with("Radio blackout. R1"))
            .count(),
        1
    );
    let open = app.look(|s| {
        let all = s.propagation.openings(now()).unwrap();
        all.bands[s.map_band()].condition() >= perfect_sdr_propagation::reports::Condition::Good
    });
    assert_eq!(
        first.iter().any(|t| t.starts_with("20 m is open")),
        open,
        "{first:?}"
    );
    app.wait(2.0);
    assert_eq!(told(&mut app), first);
}

#[gpui::test]
fn other_programs_read_the_sun(cx: &mut TestAppContext) {
    let mut app = start(cx, Device::Computer);
    app.call("show", json!({"screen": "Propagation"}));
    app.wait(1.0);
    let state = app.call("propagation", json!({}));
    assert_eq!(state["a_index"], 5.0, "{state}");
    assert_eq!(state["last_days"][0]["sunspots"], 36.0);
    assert_eq!(state["last_days"].as_array().unwrap().len(), 7);
    assert_eq!(state["last_flare"]["class"], "M2.0");
    assert_eq!(state["solar_wind"]["km_per_s"], 406.0);
    assert!(state["vhf"]["sporadic_e"].as_str().unwrap().len() > 20);
}

/// The other test of the languages only sees the view with the map.
#[gpui::test]
fn the_charts_speak_other_languages(cx: &mut TestAppContext) {
    for language in ["Deutsch", "Türkçe"] {
        for device in Device::ALL {
            let mut app = start(cx, device);
            let values = json!({"Language": language, "Show info buttons": true});
            app.call("set", json!({"values": values}));
            app.listen();
            tests::missed();
            app.look(|s| s.show_the_sun());
            app.wait(1.0);
            app.look(|s| {
                let words = s.vhf_words().map(|w| w.1.to_string());
                let all = [s.month_words(), s.cycle_words(), s.flare_words()];
                let all = all.into_iter().chain(words).chain(s.solar_parts());
                for text in all.chain(s.propagation.told.rung.clone()) {
                    words::t(text);
                }
            });
            let small = |t: &str| {
                let letters = |w: &str| w.len() > 3 && w.chars().all(|c| c.is_ascii_lowercase());
                t.split(' ').any(letters)
            };
            let mut missed = app.look(|_| tests::missed());
            missed.retain(|t| small(t));
            assert!(missed.is_empty(), "{language}, {device:?}: {missed:#?}");
        }
    }
}
