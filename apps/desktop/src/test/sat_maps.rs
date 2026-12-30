// SPDX-License-Identifier: MPL-2.0

//! The sky at another time, several satellites on the map, other stations and windows of satellites in the whole app.

use gpui::TestAppContext;
use serde_json::{Value, json};

use super::{Device, Running};
use crate::orbit::{MOON, SATELLITES};
use crate::sat::View;
use crate::sat::maps::{self, scene};
use crate::sat::together::{self, Other};
use crate::station::{Screen, now};
use crate::windows::Module;

fn ready(cx: &mut TestAppContext, device: Device) -> Running {
    let mut app = Running::start(cx, device);
    app.call(
        "set",
        json!({"values": {"Callsign": "Q1ABC", "Grid locator": "JO40"}}),
    );
    app.wait(1.5);
    app.look(|s| {
        s.sky.hurry(now());
        s.show_sat(View::Map);
    });
    app.wait(0.2);
    app
}

fn index(name: &str) -> usize {
    SATELLITES.iter().position(|s| s.name == name).unwrap()
}

/// Asks until the times with others are there.
fn times(app: &mut Running, arguments: Value) -> Value {
    let mut arguments = arguments;
    arguments["with_others"] = true.into();
    for _ in 0..1200 {
        let found = app.call("sky", arguments.clone())["with_others"].clone();
        if found["calculating"] == false {
            return found;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    panic!("the times did not come");
}

#[gpui::test]
fn desktop_map_replaces_one_location_prompt_with_the_first_visible_pass(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.look(|s| s.show_sat(View::Map));
    app.listen();
    let prompt = |app: &mut Running| {
        app.heard()
            .into_iter()
            .filter(|n| n.role == "Button" && n.name == "My location")
            .count()
    };
    assert_eq!(prompt(&mut app), 1);
    let names = app.names();
    assert!(!names.iter().any(|n| n.contains("your location is missing")));
    assert!(
        names.iter().any(|n| n.contains("145.8000 MHz")),
        "{names:?}"
    );

    let tracked = app.look(|s| s.tracked);
    app.call("set", json!({"values": {"Grid locator": "JO40"}}));
    app.wait(1.5);
    app.look(|s| s.sky.hurry(now()));
    app.wait(0.2);
    let first = app.look(|s| *s.passes_shown().first().copied().unwrap());
    assert_eq!(prompt(&mut app), 0);
    let summary = format!("Next pass · {} · ", first.satellite().name);
    let names = app.names();
    assert!(names.iter().any(|n| n.starts_with(&summary)), "{names:?}");
    assert_eq!(app.look(|s| s.tracked), tracked);
}

#[gpui::test]
fn the_sky_goes_to_another_time_and_back(cx: &mut TestAppContext) {
    let mut app = ready(cx, Device::Computer);
    let state = app.call("sky", json!({"time": "2027-01-02T03:04", "speed": 0}));
    assert_eq!(state["time_utc"], "2027-01-02T03:04:00Z");
    assert_eq!(
        (&state["is_now"], &state["speed"]),
        (&json!(false), &json!(0.0))
    );
    app.look(|s| {
        assert!(s.is_sky_elsewhen() && s.has_time_bar());
        let before = s.sky_time();
        s.step_sky(600.0);
        assert!((s.sky_time() - before - 600.0).abs() < 0.01);
        // What the radio and the alarms go by has not moved.
        assert!(s.pass_in_view().is_none_or(|p| p.set > now()));
    });
    let state = app.call("sky", json!({"time": "+1 d"}));
    assert_eq!(state["time_utc"], "2027-01-03T03:14:00Z");
    // Typed, with the key at the end.
    app.look(|s| s.edit(maps::AT));
    app.call(
        "input",
        json!({"action": "type", "text": "2027-02-01 12:00"}),
    );
    app.call("input", json!({"action": "key", "text": "enter"}));
    app.look(|s| assert_eq!(s.sat_date(s.sky_time()), "2027-02-01"));
    let state = app.call("sky", json!({"time": "now"}));
    assert_eq!(state["is_now"], true);
    app.look(|s| assert!((s.sky_time() - now()).abs() < 1.0 && !s.has_time_bar()));
    assert!(app.try_call("sky", json!({"time": "soon"})).is_err());
}

#[gpui::test]
fn a_pass_of_another_time_is_shown(cx: &mut TestAppContext) {
    let mut app = ready(cx, Device::Computer);
    let pass = app.look(|s| {
        s.track(index("ISS"));
        s.set_sky_time(now() + 20.0 * 86_400.0);
        s.pass_at(s.tracked, s.sky_time()).expect("a pass")
    });
    assert!(pass.rise > now() + 19.9 * 86_400.0 && pass.highest > 0.0);
    app.wait(0.2);
    app.look(|s| {
        // In the middle of it the satellite is up.
        s.set_sky_time((pass.rise + pass.set) / 2.0);
        let up = s.sky.view(s.tracked, s.sky_time()).unwrap().elevation;
        assert!(up > 0.0);
        // Found from another moment, the end differs by a hair.
        let set = s.pass_at(s.tracked, s.sky_time()).unwrap().set;
        assert!((set - pass.set).abs() < 0.1);
        assert!(s.is_sky_too_far(s.tracked));
    });
    app.wait(0.2);
}

#[gpui::test]
fn several_satellites_are_drawn(cx: &mut TestAppContext) {
    let mut app = ready(cx, Device::Computer);
    let state = app.call("sky", json!({"satellites": "QO-100, Moon"}));
    let names: Vec<_> = state["satellites"].as_array().unwrap().iter().collect();
    assert_eq!(names.len(), 3, "{state:#}");
    assert!(state["sun"]["latitude"].as_f64().unwrap().abs() < 23.6);
    app.look(|s| {
        assert_eq!(s.plotted().len(), 3);
        assert!(s.map_legend(&s.plotted(), 0xffffff).is_some());
        assert!(s.map_legend(&[0], 0xffffff).is_none());
        assert!(s.satellites_on_maps().contains(&index("QO-100")));
        s.plot_or_not(index("Moon"));
        assert_eq!(s.plotted().len(), 2);
    });
    // Every way to draw it, without a panic.
    for (name, all) in [
        (
            maps::LABELS,
            vec!["Azimuth and elevation", "Distance and height", "Position"],
        ),
        (maps::PICTURE, vec!["Relief", "Plain"]),
        (maps::BEFORE, vec!["0 min", "45 min"]),
        (maps::AFTER, vec!["180 min", "10 min"]),
    ] {
        for value in all {
            app.call("set", json!({"values": {name: value}}));
            app.wait(0.1);
        }
    }
    assert!(
        app.try_call("sky", json!({"satellites": "Nothing"}))
            .is_err()
    );
}

#[gpui::test]
fn a_track_is_as_long_as_wanted(cx: &mut TestAppContext) {
    let mut app = ready(cx, Device::Computer);
    let length = |app: &mut Running| {
        app.look(|s| {
            let scene = s.sky.track(index("ISS"), now(), Some(0.0), Some(600.0));
            scene[1].iter().map(Vec::len).sum::<usize>()
        })
    };
    // One point every 40 seconds.
    assert_eq!(length(&mut app), 16);
}

#[gpui::test]
fn an_exact_place_fills_in_the_locator(cx: &mut TestAppContext) {
    let mut app = ready(cx, Device::Computer);
    app.call(
        "set",
        json!({"values": {maps::PLACE: "50° 0' 0\" N, 8° 30' 0\" E", "Height, m": "1000 ft"}}),
    );
    app.look(|s| {
        assert!(
            s.text("Grid locator").starts_with("JO40"),
            "{}",
            s.text("Grid locator")
        );
        let place = s.location().unwrap();
        assert!((place.latitude - 50.0).abs() < 1e-9 && (place.longitude - 8.5).abs() < 1e-9);
        assert_eq!(place.height.round(), 305.0);
    });
    // Another locator counts again.
    app.call("set", json!({"values": {"Grid locator": "JN58"}}));
    app.wait(0.2);
    app.look(|s| {
        assert_eq!(s.text(maps::PLACE), "");
        assert!((s.location().unwrap().latitude - 48.5).abs() < 0.01);
    });
    let wrong = json!({"values": {maps::PLACE: "somewhere"}});
    let answer = app.try_call("set", wrong);
    assert!(answer.is_err() || answer.unwrap().to_string().contains("no place"));
}

#[gpui::test]
fn each_callsign_has_its_own_exact_place(cx: &mut TestAppContext) {
    let mut app = ready(cx, Device::Computer);
    app.call("set", json!({"values": {maps::PLACE: "50.1, 8.6"}}));
    let add = json!({"action": "add", "callsign": "Q2XYZ", "latitude_longitude": "41.1, 29.2"});
    app.call("own_callsign", add);
    app.call(
        "own_callsign",
        json!({"action": "use", "callsign": "Q2XYZ"}),
    );
    app.wait(0.2);
    app.look(|s| assert!((s.location().unwrap().longitude - 29.2).abs() < 1e-9));
    app.call(
        "own_callsign",
        json!({"action": "use", "callsign": "Q1ABC"}),
    );
    app.wait(0.2);
    app.look(|s| assert!((s.location().unwrap().longitude - 8.6).abs() < 1e-9));
}

#[gpui::test]
fn finds_when_others_see_the_satellite_too(cx: &mut TestAppContext) {
    let mut app = ready(cx, Device::Computer);
    app.look(|s| s.track(index("ISS")));
    let note = times(&mut app, json!({}));
    assert!(note["note"].as_str().unwrap().contains("Add a station"));
    app.call("sky", json!({"add_station": "Q2XYZ", "place": "JO62"}));
    let found = times(&mut app, json!({"days": 2}));
    let first = &found["times"][0];
    assert!(found["count"].as_u64().unwrap() > 3, "{found:#}");
    assert_eq!(first["at_best"][1]["station"], "Q2XYZ");
    app.look(|s| {
        let common = s.together_now()[0].clone();
        for time in [common.from + 1.0, common.best, common.to - 1.0] {
            let at = s.sky.at(common.satellite, time).unwrap();
            for place in [s.sky.home().unwrap(), together::place("JO62").unwrap()] {
                assert!(at.seen_from(&place).elevation > -0.1);
            }
        }
        let text = s.together_text().unwrap();
        assert!(
            text.contains("Q1ABC: JO40") && text.contains("Q2XYZ: JO62"),
            "{text}"
        );
        s.copy_together();
        assert!(s.copy.is_some());
        s.save_together();
        let folder = crate::files::folder(crate::files::Folder::Documents).unwrap();
        let saved = std::fs::read_dir(folder).unwrap().flatten();
        let saved = saved.filter(|f| f.file_name().to_string_lossy().contains("Q2XYZ"));
        assert_eq!(saved.count(), 1);
    });
    // Higher for everybody is rarer.
    let high = times(&mut app, json!({"lowest_degrees": 20}));
    assert!(high["count"].as_u64() < found["count"].as_u64());
    // A click shows the best moment on the map.
    app.look(|s| {
        s.show_sat(View::Together);
        let common = s.together_now().first().cloned();
        if let Some(common) = common {
            s.show_common(&common);
            assert!(s.sat.view == View::Map && (s.sky_time() - common.best).abs() < 1.0);
            s.back_to_now();
        }
    });
    app.wait(0.2);
}

#[gpui::test]
fn stations_are_kept_changed_and_removed(cx: &mut TestAppContext) {
    let mut app = ready(cx, Device::Computer);
    app.look(|s| s.show_sat(View::Together));
    app.look(|s| {
        s.texts.insert(together::NAME, "Q2XYZ".into());
        s.texts.insert(together::PLACE, "nowhere".into());
        s.add_typed_station();
        assert!(s.other_stations().is_empty());
        s.texts.insert(together::PLACE, "50.5, 10.25".into());
        s.add_typed_station();
        assert_eq!(s.text(together::NAME), "");
        assert_eq!(s.stations_ticked().len(), 1);
        s.tick_station(0);
        assert_eq!(s.stations_ticked().len(), 0);
        s.change_station(0);
        s.texts.insert(together::PLACE, "JO50".into());
        s.add_typed_station();
        let kept = Other {
            name: "Q2XYZ".into(),
            place: "JO50".into(),
            on: false,
        };
        assert_eq!(s.other_stations(), [kept]);
    });
    app.wait(3.0);
    app = app.start_again(cx);
    app.look(|s| {
        assert_eq!(s.other_stations().len(), 1);
        s.remove_station(0);
        assert!(s.other_stations().is_empty());
    });
}

#[gpui::test]
fn a_contact_becomes_a_station(cx: &mut TestAppContext) {
    let mut app = ready(cx, Device::Computer);
    let contact = "<CALL:5>Q2XYZ <QSO_DATE:8>20261224 <TIME_ON:4>1000 <GRIDSQUARE:4>JO62 <MODE:2>FM <FREQ:7>145.800 <EOR>";
    app.call("logbook", json!({"action": "import", "adif": contact}));
    app.look(|s| {
        let place = s.contacts.iter().position(|c| !c.grid.is_empty()).unwrap();
        s.contact = place;
        let (call, grid) = (
            s.contacts[place].call.clone(),
            s.contacts[place].grid.clone(),
        );
        s.add_station_of_contact();
        let all = s.other_stations();
        assert_eq!(
            (all[0].name.clone(), all[0].place.clone()),
            (call.clone(), grid)
        );
        // Only the callsign is enough for one that is in the logbook.
        s.remove_station(0);
        s.texts.insert(together::NAME, call[..2].into());
        assert!(s.stations_like_typed().contains(&call));
        assert!(s.put_station(None, &call, "").is_ok());
        // Of a spot, the locator is taken if there is one.
        s.add_station_of_spot(&perfect_sdr_cluster::Spot {
            call: "Q3DEF".into(),
            frequency: 14e6,
            mode: "CW".into(),
            time: now(),
            grid: "KN41".into(),
            ..Default::default()
        });
        assert_eq!(s.other_stations()[1].place, "KN41");
    });
}

#[gpui::test]
fn a_satellite_has_a_window_of_its_own(cx: &mut TestAppContext) {
    let mut app = ready(cx, Device::Computer);
    app.call("sky", json!({"window": "ISS"}));
    app.call("sky", json!({"window": "Moon"}));
    app.wait(0.5);
    let state = app.call("sky", json!({}));
    assert_eq!(state["windows"].as_array().unwrap().len(), 2, "{state:#}");
    app.look(|s| {
        assert!(s.is_out(Module::Satellite(MOON)));
        assert_eq!(s.window_title(Module::Satellite(25544)), "ISS");
        // The followed satellite is another one all the time.
        s.track(index("QO-100"));
        s.put_all_back();
        assert!(s.satellite_windows().is_empty());
    });
    app.wait(0.2);
}

#[gpui::test]
fn google_earth_gets_a_file(cx: &mut TestAppContext) {
    let mut app = ready(cx, Device::Computer);
    app.call(
        "sky",
        json!({"satellites": "QO-100", "add_station": "Q2XYZ", "place": "JO62"}),
    );
    let text = app.look(|s| s.earth_file());
    for part in [
        "<name>ISS</name>",
        "<name>QO-100</name>",
        "<name>Q1ABC</name>",
        "<name>Q2XYZ</name>",
        "<tilt>45</tilt>",
        "<altitudeMode>absolute</altitudeMode>",
        "<name>Footprint</name>",
    ] {
        assert!(text.contains(part), "{part}: {text}");
    }
    assert_eq!(
        text.matches("<Placemark>").count(),
        text.matches("</Placemark>").count()
    );
    app.call("set", json!({"values": {maps::earth::SWITCH: true}}));
    app.wait(0.2);
    let state = app.call("sky", json!({}));
    let link = state["google_earth"]["file"].as_str().unwrap().to_string();
    assert!(
        std::fs::read_to_string(&link)
            .unwrap()
            .contains("NetworkLink")
    );
    let data = std::path::Path::new(&link).with_file_name("satellites.kml");
    assert!(data.exists());
}

#[gpui::test]
fn every_layout_draws_all_of_it(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = ready(cx, device);
        app.call("sky", json!({"satellites": "QO-100", "time": "+2 h"}));
        app.call("sky", json!({"add_station": "Q2XYZ", "place": "JO62"}));
        app.call(
            "set",
            json!({"values": {"Picture of the satellite map": "Relief", together::WHICH: together::EVERY}}),
        );
        for view in [View::Map, View::Together] {
            app.look(|s| s.show_sat(view));
            app.wait(0.5);
        }
        times(&mut app, json!({}));
        app.listen();
        app.wait(0.3);
        let heard = app.heard();
        assert!(heard.iter().any(|n| n.name == "Q2XYZ"), "{device:?}");
        app.look(|s| {
            assert_eq!(s.screen, Screen::Satellites);
            let scene = s.sat_scene(&s.plotted(), s.sky_time(), 0xffffff);
            assert!(scene.dot().is_some() && scene.home().is_some());
        });
    }
}

#[test]
fn colors_do_not_run_out() {
    assert_eq!(scene::colors(0xffffff, 30).len(), 30);
}
