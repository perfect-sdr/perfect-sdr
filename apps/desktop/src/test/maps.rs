// SPDX-License-Identifier: MPL-2.0

//! The maps of the world, what a click on them does, and the Radio Screen.

use std::time::Duration;

use gpui::TestAppContext;
use serde_json::json;

use super::{Device, Running, folder};
use crate::chart::{DARK, DARKS, LIGHT, LIGHTS};
use crate::phone::Page;
use crate::propagation::MAP_SWITCHES;
use crate::radio_screen::{AFTER, FULL_AFTER};
use crate::station::*;
use crate::tablet::Sheet;
use crate::world::{FACE, FACES};

/// In Germany, Japan and New Zealand.
const CONTACTS: &str = "<CALL:5>Q1ABC<QSO_DATE:8>20261224<TIME_ON:6>183000<BAND:3>20m<MODE:3>FT8<GRIDSQUARE:4>JO40<EOR>\
    <CALL:5>Q2XYZ<QSO_DATE:8>20261225<TIME_ON:6>071500<BAND:3>40m<MODE:2>CW<GRIDSQUARE:4>PM95<EOR>\
    <CALL:5>Q3ABC<QSO_DATE:8>20261225<TIME_ON:6>073000<BAND:3>40m<MODE:2>CW<GRIDSQUARE:4>RE78<EOR>";

const ISTANBUL: (f64, f64) = (41.0, 29.0);

fn start(cx: &mut TestAppContext, device: Device) -> Running {
    let mut app = Running::start(cx, device);
    app.call("set", json!({"values": {"Grid locator": "KN41"}}));
    app.wait(1.0);
    app
}

/// Everything at once, on both maps, on every device and in the logbook.
#[gpui::test]
fn draws_both_maps_with_everything(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = start(cx, device);
        app.call("logbook", json!({"action": "import", "adif": CONTACTS}));
        for name in MAP_SWITCHES {
            app.call("set", json!({"values": {name: true}}));
        }
        for face in FACES {
            app.call("set", json!({"values": {FACE: face}}));
            app.look(|s| {
                assert_eq!(s.face().is_flat(), face == FACES[0]);
                s.pick_place(Some((35.7, 139.7)));
                s.show_air("Map");
                s.open_map_sheet();
            });
            app.wait(0.2);
            for (light, dark) in LIGHTS.into_iter().zip(DARKS) {
                app.call("set", json!({"values": {LIGHT: light, DARK: dark}}));
            }
            app.look(|s| s.show_contact_map());
            app.wait(0.2);
        }
        for window in ["propagation map", "contact map"] {
            if device == Device::Computer {
                app.call("window", json!({"window": window, "action": "out"}));
                app.wait(0.2);
            }
        }
    }
}

#[gpui::test]
fn shows_another_time_and_a_place(cx: &mut TestAppContext) {
    let mut app = start(cx, Device::Computer);
    let given = json!({"time": "2026-06-21 12:00", "place": "JO40"});
    let state = app.call("world_map", given);
    assert_eq!(state["time"], "2026-06-21 12:00 UTC");
    let north = state["sun_above"]["latitude"].as_f64().unwrap();
    assert!((north - 23.4).abs() < 0.1, "{north}");
    assert_eq!(state["station"]["light"], "Day");
    assert_eq!(state["place"]["grid"], "JO40");
    let km = state["place"]["km"].as_f64().unwrap();
    assert!((1700.0..2000.0).contains(&km), "{km}");
    app.look(|s| s.shift_map_time(12.0));
    let state = app.call("world_map", json!({}));
    assert_eq!(state["station"]["light"], "Night");
    let state = app.call("world_map", json!({"time": "now", "place": "none"}));
    assert_eq!(
        (state["time"].as_str(), state["place"].is_null()),
        (Some("Now"), true)
    );
    for wrong in [
        json!({"time": "noon"}),
        json!({"place": "Q"}),
        json!({"picture": "/none.png"}),
    ] {
        assert!(app.try_call("world_map", wrong).is_err());
    }
    // Without a rotator there is nothing to turn.
    let turn = app.try_call("world_map", json!({"place": "JO40", "turn_antenna": true}));
    assert!(turn.is_err());
}

#[gpui::test]
fn takes_an_own_picture(cx: &mut TestAppContext) {
    let mut app = start(cx, Device::Computer);
    let place = folder("earth");
    std::fs::create_dir_all(&place).unwrap();
    let (good, wrong) = (place.join("earth.png"), place.join("square.png"));
    image::RgbImage::new(400, 200).save(&good).unwrap();
    image::RgbImage::new(200, 200).save(&wrong).unwrap();
    let use_it = |app: &mut Running, path: &std::path::Path| {
        app.try_call("world_map", json!({"picture": path}))
    };
    let answer = use_it(&mut app, &wrong).unwrap_err();
    assert!(answer.contains("twice as wide"), "{answer}");
    assert_eq!(use_it(&mut app, &good).unwrap()["own_picture"], true);
    app.look(|s| s.show_air("Map"));
    app.call("set", json!({"values": {FACE: FACES[1]}}));
    app.wait(0.2);
    // It is a copy, and is there again after a start.
    std::fs::remove_dir_all(&place).unwrap();
    let mut app = app.start_again(cx);
    assert!(app.look(|s| s.has_map_picture()));
    let state = app.call("world_map", json!({"picture": "none"}));
    assert_eq!(state["own_picture"], false);
}

/// A click in the middle of the map around the station is the station, on any device.
#[gpui::test]
fn a_click_marks_the_place(cx: &mut TestAppContext) {
    for device in [Device::Computer, Device::Ipad, Device::Iphone] {
        let mut app = start(cx, device);
        app.call("set", json!({"values": {FACE: FACES[1]}}));
        app.look(|s| s.show_the_map());
        app.wait(0.2);
        let middle = app.look(|s| {
            let places = s.places.borrow();
            places.get(&Place::Globe).expect("a map").center()
        });
        let (x, y) = (f32::from(middle.x), f32::from(middle.y));
        app.call("input", json!({"action": "click", "x": x, "y": y}));
        app.wait(0.1);
        let at = app.look(|s| s.picked().expect("a place").at);
        let off = (at.0 - ISTANBUL.0).hypot(at.1 - ISTANBUL.1);
        // The locator is the middle of a square.
        assert!(off < 2.0, "{device:?}: {at:?}");
    }
}

#[gpui::test]
fn contacts_go_to_google_earth(cx: &mut TestAppContext) {
    let mut app = start(cx, Device::Computer);
    app.call("logbook", json!({"action": "import", "adif": CONTACTS}));
    for (format, begins) in [("Map (KML)", "<?xml"), ("Map (GeoJSON)", "{")] {
        let done = app.call("logbook", json!({"action": "export", "format": format}));
        let file = done["files"][0].as_str().unwrap();
        let text = std::fs::read_to_string(file).unwrap();
        assert!(text.starts_with(begins), "{text}");
        assert!(text.contains("Q2XYZ") && text.contains("139."), "{text}");
    }
}

#[gpui::test]
fn the_radio_screen_comes_and_goes(cx: &mut TestAppContext) {
    let mut app = start(cx, Device::Computer);
    let minutes = |n: u64| Duration::from_secs(n * 60 + 1);
    let is_open = |app: &mut Running| app.look(|s| s.radio_screen.open);
    app.look(|s| s.radio_screen.wait(minutes(600)));
    app.wait(0.2);
    assert!(!is_open(&mut app), "it is off at first");
    app.look(|s| s.use_radio_screen());
    app.call(
        "set",
        json!({"values": {AFTER: "5 min", FULL_AFTER: "10 min"}}),
    );
    app.look(|s| s.radio_screen.wait(minutes(4)));
    app.wait(0.2);
    assert!(!is_open(&mut app));
    app.look(|s| s.radio_screen.wait(minutes(1)));
    app.wait(0.2);
    assert!(is_open(&mut app));
    assert!(!app.look(|s| s.radio_screen.is_filled()));
    app.look(|s| s.radio_screen.wait(minutes(10)));
    app.wait(0.2);
    assert!(app.look(|s| s.radio_screen.is_filled()));
    app.call("input", json!({"action": "key", "text": "a"}));
    app.wait(0.2);
    assert!(!is_open(&mut app));
    // It does not come while a window is open.
    app.look(|s| s.dialog = Some(Dialog::Radios));
    app.look(|s| s.radio_screen.wait(minutes(5)));
    app.wait(0.2);
    assert!(!is_open(&mut app));
    app.look(|s| s.dialog = None);
    // Opened by hand it stays until Escape.
    for device in Device::ALL {
        let mut app = start(cx, device);
        let state = app.call("world_map", json!({"radio_screen": true}));
        assert_eq!(state["radio_screen"], true);
        app.wait(0.2);
        app.call("input", json!({"action": "key", "text": "b"}));
        assert!(is_open(&mut app), "{device:?}");
        app.call("input", json!({"action": "key", "text": "escape"}));
        assert!(!is_open(&mut app), "{device:?}");
    }
}

impl Station {
    /// What the maps can show, to choose from.
    pub fn open_map_sheet(&mut self) {
        match self.phone.on {
            true => self.open_page(Page::AirOptions),
            false => self.tablet.open(Sheet::PropagationMap),
        }
    }

    fn show_contact_map(&mut self) {
        self.tablet.close();
        self.show(Screen::Logbook);
        match self.phone.on {
            true => self.open_page(Page::ContactMap),
            false => self.tablet.contact_map = true,
        }
    }
}
