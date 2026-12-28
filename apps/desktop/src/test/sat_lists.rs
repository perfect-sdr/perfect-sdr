// SPDX-License-Identifier: MPL-2.0

//! Frequencies, groups and favorites of the satellites, changed like a person or another program would.

use gpui::TestAppContext;
use serde_json::{Value, json};

use super::{Device, Running};
use crate::catalog::{Only, tests::all};
use crate::orbit::{BUILT_IN, SATELLITES};
use crate::sat::View;
use crate::sat::lists::{
    CALLED, Column, DOWN, GROUP, Kind, LINK, NAME, NUMBER, SHOWN, Scope, UP, WIDTH,
};
use crate::station::{Screen, Station};

const ISS: u64 = 25544;
const SO_50: u64 = 27607;

fn data(app: &mut Running, given: Value) -> Value {
    app.call("satellite_data", given)
}

fn index(number: u64) -> usize {
    SATELLITES.place(number).unwrap()
}

/// An app that has loaded the made-up list of all satellites.
fn started(cx: &mut TestAppContext, device: Device) -> Running {
    let mut app = Running::start(cx, device);
    app.fill();
    app.look(loaded);
    app
}

fn loaded(s: &mut Station) {
    s.catalog.fill(all());
    s.catalog_came();
}

#[gpui::test]
fn a_changed_frequency_stays(cx: &mut TestAppContext) {
    let mut app = started(cx, Device::Computer);
    let before = app.look(|s| s.satellites_wanted());
    // One that came with the app.
    let answer = data(
        &mut app,
        json!({
            "action": "change_frequency", "satellite": "SO-50", "frequency": 1, "down_mhz": 436.8, "tone_hz": 88.5,
            "comment": "Heard at noon",
        }),
    );
    let first = &answer["satellite"]["frequencies"][0];
    assert_eq!(
        (&first["down_mhz"], &first["tone_hz"], &first["up_mhz"]),
        (&json!(436.8), &json!(88.5), &json!(145.85))
    );
    // At once, everywhere, at the same position.
    app.look(|s| {
        let i = index(SO_50);
        assert_eq!(s.tracked, i);
        assert_eq!(SATELLITES[i].channels[0].down, 436.8);
        assert_eq!(SATELLITES[i].send_for(436.8), Some(145.85));
        assert!(!SATELLITES[i].added);
        assert_eq!(s.satellites_wanted(), before);
        // Its list still decides whether it is a favorite.
        s.toggle("List of amateur satellites");
        assert!(!s.has_satellite(i));
        s.toggle("List of amateur satellites");
        assert!(s.has_satellite(i));
    });
    // One of the database that is no favorite, and does not become one.
    let answer = data(
        &mut app,
        json!({
            "action": "add_frequency", "satellite": "FO-99", "kind": "Repeater", "name": "Voice", "down_mhz": 435.1,
            "up_mhz": 145.9, "mode": "NFM", "send_mode": "NFM",
        }),
    );
    assert_eq!(answer["satellite"]["favorite"], false);
    assert_eq!(answer["satellite"]["own_frequencies"], true);
    assert_eq!(answer["satellite"]["frequencies"][2]["name"], "Voice");
    // Star and take the star away: what was changed stays.
    for (action, on) in [("star", true), ("unstar", false)] {
        let answer = data(&mut app, json!({"action": action}));
        assert_eq!(answer["satellite"]["favorite"], on);
        assert_eq!(answer["satellite"]["frequencies"][2]["down_mhz"], 435.1);
    }
    let state = app.call("satellite", json!({"find": "fo99"}));
    assert_eq!(state["satellites"][0]["bands"], "145, 435 MHz");

    // After a restart, before and after the list is loaded again.
    app.wait(3.0);
    let mut app = app.start_again(cx);
    for _ in 0..2 {
        app.look(|s| {
            let i = index(424_242);
            assert_eq!(SATELLITES[i].channels.len(), 3);
            assert!(!s.has_satellite(i));
            let so_50 = &SATELLITES[index(SO_50)];
            assert_eq!(so_50.channels[0].comment, "Heard at noon");
            assert!(s.has_satellite(index(SO_50)));
            loaded(s);
            let entry = s.all_satellites("FO-99", Only::All).remove(0);
            assert_eq!(entry.frequencies(), 3);
        });
    }
    // And back.
    for (name, count) in [("SO-50", 1), ("FO-99", 2)] {
        let answer = data(&mut app, json!({"action": "reset", "satellite": name}));
        assert_eq!(answer["satellite"]["own_frequencies"], false);
        let frequencies = answer["satellite"]["frequencies"].as_array().unwrap();
        assert_eq!(frequencies.len(), count);
    }
    app.look(|s| {
        assert_eq!(
            SATELLITES[index(SO_50)].channels[0],
            BUILT_IN[2].channels[0]
        );
        assert!(!s.config.set.contains_key("Satellite 27607"));
        assert!(!s.config.set.contains_key("Satellite 424242"));
    });
}

#[gpui::test]
fn older_versions_can_read_the_line(cx: &mut TestAppContext) {
    let mut app = started(cx, Device::Computer);
    let give = json!({"action": "change_frequency", "satellite": "ISS", "frequency": 3, "down_mhz": 437.801});
    data(&mut app, give);
    let line = app.look(|s| s.config.set["Satellite 25544"].clone());
    // They look for exactly this.
    let line: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(line["name"], "ISS");
    assert_eq!(line["weather"], false);
    let channels = line["channels"].as_array().unwrap();
    assert_eq!(channels.len(), 4);
    for c in channels {
        assert!(c["down"].is_number() && c["name"].is_string() && c["mode"].is_string());
        assert!(c["up"].is_string() || c["up"].is_null());
    }
    // And their lines are read here: a favorite of a built-in one does not freeze its frequencies.
    app.look(|s| {
        let old = r#"{"name": "ISS", "weather": false, "channels": [{"name": "Old", "down": 1.0, "mode": "CW"}]}"#;
        s.set_control("Satellite 25544", Some(old));
        assert_eq!(SATELLITES[0].channels.len(), 4);
        assert!(s.has_satellite(0));
        s.set_control("Satellite 25544", Some("out"));
        assert!(!s.has_satellite(0));
        s.set_control("Satellite 25544", None);
        assert!(s.has_satellite(0));
    });
}

#[gpui::test]
fn another_device_changes_a_frequency(cx: &mut TestAppContext) {
    let mut app = started(cx, Device::Computer);
    let one = r#"{"name": "FO-99", "weather": false, "own": true, "favorite": true,
        "before": [{"name": "First", "down": 145.9, "mode": "CW"}],
        "channels": [{"name": "Mine", "down": 145.8, "mode": "LSB", "up": "435.000"}]}"#;
    app.look(|s| {
        s.set_control("Satellite 424242", Some(one));
        let i = index(424_242);
        assert_eq!(SATELLITES[i].channels[0].name, "Mine");
        assert_eq!(SATELLITES[i].channels[0].receive_mode().label(), "LSB");
        assert!(s.has_satellite(i) && s.has_own_channels(i));
        // It was taken back there.
        s.set_control("Satellite 424242", None);
        assert_eq!(SATELLITES[i].channels[0].name, "First");
        assert!(!s.has_satellite(i));
    });
}

#[gpui::test]
fn frequencies_are_edited_in_the_form(cx: &mut TestAppContext) {
    for device in [Device::Computer, Device::Ipad, Device::Iphone] {
        let mut app = started(cx, device);
        app.look(|s| {
            s.track(index(SO_50));
            s.edit_frequencies();
            s.new_sat_channel();
            s.edit(DOWN);
        });
        for text in ["145,8", "437.5"] {
            app.call("input", json!({"action": "type", "text": text}));
            app.call("input", json!({"action": "key", "text": "tab"}));
        }
        app.look(|s| {
            assert_eq!(s.text(UP), "437.5", "{device:?}");
            s.swap_down_and_up();
            assert_eq!((s.text(DOWN), s.text(UP)), ("437.5", "145,8"));
            s.edit(NAME);
        });
        app.call("input", json!({"action": "type", "text": "Test"}));
        app.call("input", json!({"action": "key", "text": "enter"}));
        app.look(|s| {
            let channels = SATELLITES[index(SO_50)].channels;
            assert_eq!((channels[1].name, channels[1].up), ("Test", "145.800"));
            assert_eq!(Kind::of(&channels[1]), Kind::Repeater);
            // Up, down, and not further.
            for _ in 0..2 {
                s.move_channel(1, true);
                assert_eq!(SATELLITES[s.tracked].channels[0].name, "Test");
                assert_eq!(s.channel_form().unwrap().channel, Some(0));
                s.move_channel(0, true);
                s.move_channel(0, false);
                assert_eq!(s.channel_form().unwrap().channel, Some(1));
            }
            s.copy_down_to_up();
            assert_eq!(s.text(UP), "437.500");
            s.copy_up_to_down();
            // What makes no sense is not taken.
            for wrong in ["", "abc", "-1", "0"] {
                s.texts.insert(DOWN, wrong.into());
                assert!(s.save_sat_channel().is_err(), "{wrong}");
            }
            s.delete_sat_channel(1);
            assert_eq!(SATELLITES[s.tracked].channels.len(), 1);
            s.undo_satellites();
            assert_eq!(SATELLITES[s.tracked].channels.len(), 2);
            s.undo_satellites();
        });
        app.wait(0.2);
    }
}

#[gpui::test]
fn groups_limit_what_is_shown(cx: &mut TestAppContext) {
    let mut app = started(cx, Device::Computer);
    let all = app.look(|s| s.satellites_wanted().len());
    data(&mut app, json!({"action": "add_group", "group": "FM only"}));
    for name in ["SO-50", "FO-99", "ISS"] {
        let give = json!({"action": "put_in_group", "group": "FM only", "satellite": name});
        data(&mut app, give);
    }
    for wrong in ["fm ONLY", "Weather", " "] {
        assert!(app.look(|s| s.add_group(wrong)).is_err(), "{wrong}");
    }
    app.wait(3.0);
    let mut app = app.start_again(cx);
    app.call(
        "set",
        json!({"values": {"Grid locator": "KN41", (SHOWN): "FM only"}}),
    );
    app.wait(1.5);
    app.look(|s| {
        // Also the one that is no favorite, without the list of all satellites.
        let mut numbers: Vec<u64> = s
            .satellites_wanted()
            .iter()
            .map(|i| SATELLITES[*i].number)
            .collect();
        numbers.sort_unstable();
        assert_eq!(numbers, [ISS, SO_50, 424_242]);
        assert!(!s.has_satellite(index(424_242)));
        s.sky.hurry(crate::station::now());
        assert!(!s.passes_shown().is_empty());
        assert!(s.passes_shown().iter().all(|p| p.satellite == 0));
    });
    data(
        &mut app,
        json!({"action": "take_out_of_group", "group": "FM only", "satellite": "ISS"}),
    );
    app.look(|s| {
        s.track(index(SO_50));
        assert!(s.passes_shown().is_empty());
    });
    // Another name stays chosen, and a group that is gone is not.
    let give = json!({"action": "rename_group", "group": "FM only", "name": "Handheld"});
    let answer = data(&mut app, give);
    assert_eq!(answer["groups"][0]["name"], "Handheld");
    assert_eq!(app.look(|s| s.option(SHOWN)), "Handheld");
    let table = data(&mut app, json!({"show": "Handheld"}));
    assert_eq!(table["found"], 2);
    data(
        &mut app,
        json!({"action": "delete_group", "group": "Handheld"}),
    );
    app.look(|s| {
        assert_eq!(s.option(SHOWN), "All");
        assert_eq!(s.sat.lists.scope, Scope::Favorites);
        assert_eq!(s.satellites_wanted().len(), all);
        s.undo_satellites();
        assert_eq!(s.sat.lists.groups[0].numbers.len(), 2);
    });
}

#[gpui::test]
fn many_favorites_at_once_and_back(cx: &mut TestAppContext) {
    let mut app = started(cx, Device::Computer);
    let before = app.look(|s| s.satellites_wanted());
    let give = json!({"action": "change_frequency", "satellite": "ISS", "frequency": 1, "down_mhz": 145.8});
    data(&mut app, give);
    data(
        &mut app,
        json!({"action": "unstar_table", "show": "Favorites"}),
    );
    app.look(|s| {
        assert!(s.satellites_wanted().is_empty());
        assert!(s.has_own_channels(0));
        s.undo_satellites();
        assert_eq!(s.satellites_wanted(), before);
    });
    // Those that work, and no other.
    data(&mut app, json!({"action": "unstar_table"}));
    data(&mut app, json!({"action": "star_working"}));
    let numbers = app.look(|s| {
        let wanted = s.satellites_wanted().into_iter();
        let mut numbers: Vec<u64> = wanted.map(|i| SATELLITES[i].number).collect();
        numbers.sort_unstable();
        numbers
    });
    assert_eq!(numbers, [7530, 424_242]);
    let table = data(
        &mut app,
        json!({"show": "All satellites", "sort": "Number", "descending": true}),
    );
    let states: Vec<_> = table["table"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| (r["number"].clone(), r["state"].clone()))
        .collect();
    assert_eq!(states[0], (json!(424_242), json!("Working, amateur")));
    assert_eq!(*states.last().unwrap(), (json!(77), json!("Working")));
    data(&mut app, json!({"action": "star_table"}));
    assert!(app.look(|s| s.is_favorite(77)));
}

#[gpui::test]
fn a_satellite_is_added_by_hand(cx: &mut TestAppContext) {
    by_hand(cx, Device::Computer);
}

#[gpui::test]
fn a_satellite_is_added_by_hand_on_a_phone(cx: &mut TestAppContext) {
    by_hand(cx, Device::Iphone);
}

fn by_hand(cx: &mut TestAppContext, device: Device) {
    let mut app = started(cx, device);
    app.look(|s| {
        s.begin_by_hand();
        assert_eq!(s.editing, Some(NUMBER));
    });
    for text in ["900123", "TEST-1"] {
        app.call("input", json!({"action": "type", "text": text}));
        app.call("input", json!({"action": "key", "text": "enter"}));
    }
    app.look(|s| {
        assert_eq!(s.text(CALLED), "TEST-1");
        let i = index(900_123);
        assert_eq!((s.tracked, SATELLITES[i].name), (i, "TEST-1"));
        assert!(s.has_satellite(i) && s.is_by_hand(i) && !s.has_own_channels(i));
        s.new_sat_channel();
        s.texts
            .extend([(DOWN, "435.5".to_string()), (UP, "145.9".into())]);
        s.save_sat_channel().unwrap();
        // A number that is known opens what is there.
        s.add_by_hand("25544", "Mine").unwrap();
        assert_eq!(s.tracked, 0);
        for wrong in ["", "x", "0", "301"] {
            assert!(s.add_by_hand(wrong, "A").is_err());
        }
    });
    app.wait(3.0);
    let mut app = app.start_again(cx);
    app.look(|s| {
        let i = index(900_123);
        assert_eq!(SATELLITES[i].channels[0].up, "145.900");
        loaded(s);
        assert_eq!(s.all_satellites("test1", Only::All).len(), 1);
        s.delete_by_hand(i);
        assert!(!s.has_satellite(i));
        assert!(s.all_satellites("test1", Only::All).is_empty());
        // The same number again, with another name.
        s.add_by_hand("900123", "TEST-2").unwrap();
        assert_eq!(SATELLITES[i].name, "TEST-2");
        assert!(SATELLITES[i].channels.is_empty());
    });
}

#[gpui::test]
fn links_open_in_the_browser(cx: &mut TestAppContext) {
    let mut app = started(cx, Device::Computer);
    let answer = data(&mut app, json!({"satellite": "FO-99"}));
    let links = answer["satellite"]["links"].clone();
    assert_eq!(
        links[1]["address"],
        "https://db.satnogs.org/satellite/424242/"
    );
    let give = json!({"action": "add_link", "address": "www.example.org/fo99", "name": "Notes"});
    let answer = data(&mut app, give);
    assert_eq!(
        answer["satellite"]["links"][2]["address"],
        "https://www.example.org/fo99"
    );
    assert_eq!(answer["satellite"]["favorite"], false);
    app.look(|s| {
        let link = s.satellite_links(s.tracked).remove(2);
        s.open_satellite_link(&link);
        assert_eq!(
            s.shared.open.take().as_deref(),
            Some("https://www.example.org/fo99")
        );
        s.texts.insert(LINK, "file:///etc/passwd".into());
        s.add_typed_link();
        assert_eq!(s.satellite_links(s.tracked).len(), 3);
    });
    data(&mut app, json!({"action": "delete_link", "frequency": 3}));
    assert!(!app.look(|s| s.config.set.contains_key("Satellite 424242")));
}

#[gpui::test]
fn the_table_sorts_by_every_column(cx: &mut TestAppContext) {
    let mut app = started(cx, Device::Computer);
    app.look(|s| {
        s.show_sat(View::Details);
        s.sat.lists.scope = Scope::Favorites;
        for column in Column::ALL {
            s.sort_rows(column);
            let up: Vec<u64> = s.data_rows().iter().map(|r| r.number()).collect();
            s.sort_rows(column);
            let mut down: Vec<u64> = s.data_rows().iter().map(|r| r.number()).collect();
            // The name was chosen before.
            assert_ne!(up, down);
            down.reverse();
            assert_eq!(up, down, "{column:?}");
        }
        s.sat.lists.sort = (Column::Age, false);
        let rows = s.data_rows();
        assert_eq!(rows[0].number(), ISS);
        assert!(rows[0].age.unwrap() < 2.0 * 86_400.0 && rows[5].age.is_none());
    });
}

#[gpui::test]
fn tones_are_shown(cx: &mut TestAppContext) {
    let mut app = started(cx, Device::Computer);
    app.listen();
    app.look(|s| {
        s.show(Screen::Satellites);
        s.track(index(SO_50));
    });
    app.wait(0.2);
    let said = |app: &mut Running| -> String {
        let all = app.heard().into_iter();
        all.map(|n| format!("{} {}\n", n.name, n.value)).collect()
    };
    let below_the_map = said(&mut app);
    assert!(
        below_the_map.contains("tone 67 Hz, arm with 74.4 Hz"),
        "{below_the_map}"
    );
    app.look(|s| s.edit_frequencies());
    app.wait(0.2);
    assert!(said(&mut app).contains("tone 67 Hz, arm with 74.4 Hz"));
}

/// Several languages, and every state of the view on every device.
#[gpui::test]
fn a_child_presses_the_satellite_data(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = started(cx, device);
        app.look(|s| {
            let id = s.add_group("Morning").unwrap();
            s.put_in_group(&id, ISS, true);
            s.track(0);
        });
        for (open, step) in [(false, 43), (true, 37)] {
            app.press(step, |s| {
                s.question = None;
                s.dialog = None;
                s.show_sat(View::Details);
                s.sat.lists.open = open;
                s.sat.lists.by_hand = !open;
                if open && s.channel_form().is_none() && !SATELLITES[s.tracked].channels.is_empty()
                {
                    s.open_channel(0);
                }
            });
        }
    }
}

#[gpui::test]
fn the_satellite_data_speaks_other_languages(cx: &mut TestAppContext) {
    use crate::words::tests;
    for language in ["Deutsch", "Türkçe"] {
        for device in [Device::Computer, Device::Iphone] {
            let mut app = started(cx, device);
            app.call(
                "set",
                json!({"values": {"Language": language, "Show info buttons": true}}),
            );
            app.listen();
            tests::missed();
            app.look(|s| {
                s.texts.insert(GROUP, "Q1".into());
                s.track(index(SO_50));
                s.save_typed_group();
                s.edit_frequencies();
                s.open_channel(0);
            });
            app.wait(0.2);
            for kind in Kind::ALL {
                app.look(|s| s.sat.lists.form.as_mut().unwrap().kind = kind);
                app.wait(0.1);
            }
            app.look(|s| {
                s.texts.insert(WIDTH, "50".into());
                s.save_sat_channel().unwrap();
                s.begin_by_hand();
                s.sat.lists.scope = Scope::All;
            });
            app.wait(0.2);
            app.look(|s| {
                s.star_working();
                s.sat.lists.scope = Scope::Favorites;
            });
            app.wait(0.2);
            for step in 0..5 {
                app.look(|s| match step {
                    0 => s.undo_satellites(),
                    1 => s.undo_satellites(),
                    2 => s.star_rows(true),
                    3 => s.star_rows(false),
                    _ => {
                        let done = s.add_typed_satellite();
                        s.tell_wrong(done)
                    }
                });
                app.wait(0.1);
            }
            let words = |t: &String| {
                let long = |w: &&str| w.len() > 3 && w.chars().all(|c| c.is_ascii_lowercase());
                t.split(' ').filter(long).count()
            };
            let mut missed = app.look(|_| tests::missed());
            missed.retain(|t| words(t) > 0);
            assert!(missed.is_empty(), "{language}, {device:?}: {missed:#?}");
        }
    }
}
