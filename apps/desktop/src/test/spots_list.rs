// SPDX-License-Identifier: MPL-2.0

//! The list of DX spots: its columns, the menu of a spot, own filters, and spots of one's own.

use std::time::{Duration, Instant};

use gpui::{Modifiers, MouseButton, TestAppContext, point, px};
use perfect_sdr_cluster::{Level, Member, Program, Spot, Thing, Wants, read_line};
use serde_json::{Value, json};

use super::spots::{connected, hears, known, service, waits};
use super::{Device, Running, transceiver};
use crate::cluster::deeds::{self, Deed, SpotFile, SpotPart};
use crate::cluster::list::{self, Column};
use crate::cluster::{self, filters};
use crate::station::{Screen, Station, now};
use crate::tablet::quick_log;
use crate::words::{self, tests};

fn spot(text: &str) -> Spot {
    read_line(&format!("DX de {text}"), now()).unwrap()
}

/// Puts these into the list, the last one is the newest.
fn put(app: &mut Running, all: &[&str]) {
    app.look(|s| {
        for (i, text) in all.iter().enumerate() {
            let time = now() - (all.len() - i) as f64;
            let spot = Spot { time, ..spot(text) };
            s.cluster.spots.add(spot, now());
        }
    });
    app.wait(0.1);
}

const SOME: [&str; 4] = [
    "Q2XYZ: 14025.0 Q1DX CW up 2",
    "Q2XYZ: 14195.0 Q3ABC SSB POTA DE-0001",
    "Q4XYZ: 7150.0 Q5ABC SSB",
    "Q4XYZ: 21074.0 Q0AAA FT8",
];

fn calls(app: &mut Running) -> Vec<String> {
    app.look(|s| s.spot_rows().iter().map(|r| r.spot.call.clone()).collect())
}

fn open(cx: &mut TestAppContext, device: Device) -> Running {
    let mut app = Running::start(cx, device);
    let values = json!({
        "Callsign": "Q0ABC", "Grid locator": "KN41", "Spots to look for": "Everything", "DX spots view": "Table",
    });
    app.call("set", json!({"values": values}));
    put(&mut app, &SOME);
    app.call("show", json!({"screen": "DX spots"}));
    app
}

fn the(s: &Station, call: &str) -> Spot {
    s.cluster.spots.of(call)[0].clone()
}

#[gpui::test]
fn columns_are_chosen_and_stay(cx: &mut TestAppContext) {
    let mut app = open(cx, Device::Computer);
    app.look(|s| {
        s.add_column(Column::CqZone);
        s.add_column(Column::Marks(Thing::Country));
        s.remove_column(Column::Bearing);
        s.set_column_width(Column::Call, 140.0);
        s.move_spot_column(Column::CqZone, true);
        s.sort_spots_by(Column::Call);
        s.toggle(list::STRIPES);
    });
    app.wait(0.2);
    let before = app.look(|s| s.spot_columns());
    assert!(before.contains(&(Column::Call, 140.0)));
    let place = |c| before.iter().position(|s| s.0 == c);
    assert!(place(Column::CqZone) < place(Column::Log) && place(Column::Bearing).is_none());
    assert_eq!(calls(&mut app), ["Q0AAA", "Q1DX", "Q3ABC", "Q5ABC"]);
    app.look(|s| s.sort_spots_by(Column::Call));
    assert_eq!(calls(&mut app), ["Q5ABC", "Q3ABC", "Q1DX", "Q0AAA"]);

    app.wait(3.0);
    let mut app = app.start_again(cx);
    assert_eq!(app.look(|s| s.spot_columns()), before);
    assert_eq!(app.look(|s| s.spot_order()), (Column::Call, true));
    assert!(app.look(|s| s.is_on(list::STRIPES)));
    // A third press is the newest first again, and there is a way back to the usual columns.
    app.look(|s| {
        s.sort_spots_by(Column::Call);
        s.usual_columns();
    });
    assert_eq!(app.look(|s| s.spot_order()), (Column::Ago, false));
    assert_ne!(app.look(|s| s.spot_columns()), before);
}

#[gpui::test]
fn every_column_says_something(cx: &mut TestAppContext) {
    let mut app = open(cx, Device::Computer);
    app.look(|s| {
        while let Some(column) = s.other_columns().first().copied() {
            s.add_column(column);
        }
    });
    app.wait(0.2);
    let text = app.look(|s| s.spots_as_text());
    let lines: Vec<Vec<&str>> = text.lines().map(|l| l.split('\t').collect()).collect();
    let cell = |call: &str, name: &str| {
        let column = lines[0].iter().position(|c| *c == name).expect(name);
        let line = lines.iter().find(|l| l.contains(&call)).expect(call);
        line[column].to_string()
    };
    assert_eq!(cell("Q1DX", "MHz"), "14.0250");
    assert_eq!(cell("Q1DX", "QSX"), "14.0270");
    assert_eq!(cell("Q3ABC", "Reference"), "DE-0001");
    assert_eq!(cell("Q5ABC", "Band"), "40 m");
    assert_eq!(cell("Q5ABC", "Heard by"), "Q4XYZ");
    assert_eq!(cell("Q5ABC", "Logbook"), "New");
    // The table for a spreadsheet has the same lines.
    let table = app.look(|s| s.spots_as_table());
    assert_eq!(table.lines().count(), 5);
    assert!(table.contains("CW up 2") && table.contains("Callsign,"));
    app.look(Station::fit_columns);
    app.wait(0.2);
}

/// Somebody in Germany hears a station in Japan. Callsigns that begin with Q belong to no country.
#[gpui::test]
fn distance_and_marks_follow_the_logbook(cx: &mut TestAppContext) {
    let mut app = open(cx, Device::Computer);
    let grid = |s: &mut Station, grid: &str| {
        let mut one = spot("Q2XYZ: 14080.0 Q7ABC FT8");
        one.grid = grid.into();
        s.cluster.spots.add(one, now());
    };
    app.look(|s| grid(s, "PM95"));
    app.wait(1.5);
    let far = |app: &mut Running| {
        app.look(|s| {
            let row = &s.spot_rows()[0];
            assert_eq!(row.spot.call, "Q7ABC");
            (row.facts.distance_km.unwrap(), row.way.unwrap().bearing)
        })
    };
    let (km, bearing) = far(&mut app);
    assert!((8000.0..9500.0).contains(&km), "{km}");
    assert!((30.0..70.0).contains(&bearing), "{bearing}");
    let words = app.look(|_| crate::units::exactly(km));
    assert!(words.ends_with(" km"));
    app.call("set", json!({"values": {"Distances": "Miles"}}));
    let miles = app.look(|_| crate::units::exactly(1609.344));
    assert_eq!(miles, "1000 mi");
    // Another place of one's own counts at once.
    app.call("set", json!({"values": {"Grid locator": "PM85"}}));
    app.wait(1.0);
    assert!(far(&mut app).0 < 300.0);

    let grids = |app: &mut Running| {
        app.look(|s| {
            let rows = s.spot_rows();
            let row = &rows[0];
            let marks = s.worked_marks(&row.spot, &row.facts, Thing::Grid);
            marks.unwrap().map(|m| m.label())
        })
    };
    assert_eq!(grids(&mut app), ["New", "New", "New"]);
    let contact = json!({
        "call": "Q8ABC", "date": "2026-12-20", "time": "10:00", "frequency_hz": 14080000, "mode": "CW",
        "grid": "PM95",
    });
    app.call("log_contact", contact);
    app.wait(4.0);
    // The grid was worked on this band, but not in this kind of mode.
    assert_eq!(grids(&mut app), ["Worked", "Worked", "New"]);
    app.look(|s| {
        s.set_quick_wants(Wants::default().with(Thing::Grid, Level::Band));
    });
    assert!(!calls(&mut app).contains(&"Q7ABC".to_string()));
    app.look(|s| s.set_quick_wants(Wants::default().with(Thing::Grid, Level::Mode)));
    assert_eq!(calls(&mut app), ["Q7ABC"]);
}

#[gpui::test]
fn a_click_does_what_was_chosen(cx: &mut TestAppContext) {
    let mut app = open(cx, Device::Computer);
    let tuned = |app: &mut Running| {
        app.look(|s| {
            let rx = &s.receivers[s.selected_on(Screen::Receive)];
            (rx.frequency, rx.mode.label())
        })
    };
    app.look(|s| {
        let spot = the(s, "Q5ABC");
        s.press_spot(&spot, 1);
    });
    assert_eq!(tuned(&mut app), (7.15e6, "LSB"));
    app.call("set", json!({"values": {"Keep the mode": true}}));
    app.look(|s| {
        let spot = the(s, "Q1DX");
        s.press_spot(&spot, 1);
    });
    assert_eq!(tuned(&mut app), (14.025e6, "LSB"));
    let values = json!({"Keep the mode": false, "Click on a spot": list::LOOKS_UP});
    app.call("set", json!({"values": values}));
    app.look(|s| {
        s.texts.insert(quick_log::LINE, String::new());
        let spot = the(s, "Q3ABC");
        s.press_spot(&spot, 1);
    });
    assert_eq!(tuned(&mut app).0, 14.025e6);
    assert_eq!(app.look(|s| s.text(quick_log::LINE).to_string()), "");
    assert_eq!(app.look(|s| s.chosen_spot().unwrap().call.clone()), "Q3ABC");
    app.look(|s| {
        let spot = the(s, "Q3ABC");
        s.press_spot(&spot, 2);
    });
    assert_eq!(tuned(&mut app), (14.195e6, "USB"));
}

/// The table itself: a click, the right button and the edge of a column.
#[gpui::test]
fn the_table_is_pressed(cx: &mut TestAppContext) {
    let mut app = open(cx, Device::Computer);
    app.wait(0.3);
    let bounds = app.look(|_| {
        let list = crate::reader::Rows::of("spot rows", 4).scroll();
        list.0.borrow().base_handle.bounds()
    });
    let first = point(bounds.left() + px(60.0), bounds.top() + px(12.0));
    app.cx.simulate_click(first, Modifiers::default());
    app.wait(0.1);
    let chosen = |app: &mut Running| app.look(|s| s.chosen_spot().map(|s| s.call.clone()));
    assert_eq!(chosen(&mut app).as_deref(), Some("Q0AAA"));
    app.cx
        .simulate_mouse_down(first, MouseButton::Right, Modifiers::default());
    app.cx
        .simulate_mouse_up(first, MouseButton::Right, Modifiers::default());
    app.wait(0.2);
    assert!(app.look(|s| s.cluster.list.menu.is_some()));
    app.cx.simulate_keystrokes("escape");
    app.wait(0.1);
    assert!(app.look(|s| s.cluster.list.menu.is_none()));

    let width = |app: &mut Running| app.look(|s| s.spot_columns()[0].1);
    let before = width(&mut app);
    app.look(|s| {
        s.hold_column(Column::Ago, px(100.0), before);
        s.drag_to(point(px(150.0), px(0.0)));
        s.released();
        s.drag_to(point(px(300.0), px(0.0)));
    });
    let scale = app.look(|s| s.column_scale());
    assert!((width(&mut app) - before - 50.0 / scale).abs() < 1.0);
}

#[gpui::test]
fn the_menu_does_its_things(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = open(cx, device);
        let run = |app: &mut Running, deed: Deed, call: &str| {
            app.look(|s| {
                let spot = the(s, call);
                assert!(s.spot_deeds(&spot).contains(&deed), "{deed:?}");
                s.do_deed(deed, &spot);
            });
            app.wait(0.1);
        };
        let copied = |app: &mut Running| app.cx.read_from_clipboard().and_then(|c| c.text());
        run(&mut app, Deed::Copy, "Q1DX");
        let line = copied(&mut app).unwrap();
        assert!(line.contains("Q1DX") && line.contains("14.025"), "{line}");
        run(&mut app, Deed::Raw, "Q1DX");
        assert_eq!(
            copied(&mut app).unwrap(),
            "DX de Q2XYZ: 14025.0 Q1DX CW up 2"
        );

        run(&mut app, Deed::Send, "Q1DX");
        let filled = app.look(|s| {
            let text = |n| s.text(n).to_string();
            (text(cluster::CALL), text(deeds::QSX))
        });
        assert_eq!(filled, ("Q1DX".into(), "14.0270".into()));
        run(&mut app, Deed::Earlier, "Q3ABC");
        run(&mut app, Deed::LeaveOut, "Q3ABC");
        run(&mut app, Deed::LeaveOutSpotter, "Q5ABC");
        assert_eq!(calls(&mut app), ["Q1DX"]);
        app.look(|s| s.texts.insert(list::LEFT_OUT, String::new()));
        run(&mut app, Deed::Remove, "Q5ABC");
        assert_eq!(calls(&mut app).len(), 3);
        // Only a station in a park is spotted there.
        let has = |app: &mut Running, call: &str| {
            app.look(|s| s.spot_deeds(&the(s, call)).contains(&Deed::Park))
        };
        assert!(has(&mut app, "Q3ABC") && !has(&mut app, "Q1DX"));
        run(&mut app, Deed::Log, "Q1DX");
        assert_eq!(app.look(|s| s.screen), Screen::Logbook);
        let field = match app.look(|s| s.phone.on) {
            true => "Call",
            false => quick_log::LINE,
        };
        let typed = app.look(|s| s.text(field).trim().to_string());
        assert_eq!(typed, "Q1DX", "{device:?}");
    }
}

#[gpui::test]
fn the_reference_goes_into_the_logbook(cx: &mut TestAppContext) {
    let mut app = open(cx, Device::Computer);
    let summit = |s: &mut Station| {
        let mut one = spot("Q2XYZ: 14062.0 Q6ABC/P CW");
        one.reference = Some((Program::Sota, "DM/BW-001".into()));
        s.cluster.spots.add(one, now());
    };
    app.look(summit);
    let log = |app: &mut Running, call: &str| {
        app.look(|s| {
            let id = perfect_sdr_logbook::new_id();
            let entry = s.new_entry(call);
            s.save_entry(&id, entry).unwrap();
            let entry = s.entry(&id).unwrap();
            ["POTA_REF", "SOTA_REF"].map(|f| entry.get(f).to_string())
        })
    };
    app.look(|s| {
        let spot = the(s, "Q3ABC");
        s.hear_spot(&spot);
    });
    // Another station has nothing to do with the park.
    assert_eq!(log(&mut app, "Q9ABC"), ["", ""]);
    assert_eq!(log(&mut app, "Q3ABC"), ["DE-0001", ""]);
    app.look(|s| {
        let spot = the(s, "Q6ABC/P");
        s.hear_spot(&spot);
    });
    assert_eq!(log(&mut app, "Q3ABC"), ["", ""]);
    assert_eq!(log(&mut app, "Q6ABC/P"), ["", "DM/BW-001"]);
}

#[gpui::test]
fn split_comes_from_the_comment(cx: &mut TestAppContext) {
    let (mut app, told) = transceiver::connected(cx);
    put(&mut app, &SOME);
    let take = |app: &mut Running, call: &str| {
        app.look(|s| {
            let spot = the(s, call);
            s.hear_spot(&spot);
        });
        app.wait(1.0);
    };
    let has = |app: &mut Running, what: &str| {
        for _ in 0..200 {
            if transceiver::has(&told, what) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
            app.wait(0.05);
        }
        false
    };
    // Not before somebody wants it.
    take(&mut app, "Q1DX");
    assert!(!transceiver::has(&told, "FB00014027000"));
    app.call("set", json!({"values": {"Split from the comment": true}}));
    take(&mut app, "Q1DX");
    let all = told.lock().unwrap().clone();
    assert!(has(&mut app, "FB00014027000"), "{all:?}");
    assert!(has(&mut app, "FT1"), "{:?}", told.lock().unwrap());
    told.lock().unwrap().clear();
    take(&mut app, "Q5ABC");
    assert!(
        has(&mut app, "FT0") || has(&mut app, "FR0"),
        "{:?}",
        told.lock().unwrap()
    );
}

#[gpui::test]
fn an_own_spot_can_have_split(cx: &mut TestAppContext) {
    let (mut app, heard) = connected(cx, Device::Computer);
    known(&mut app, 3);
    let given = json!({
        "action": "send", "call": "Q6ABC", "comment": "loud", "frequency_hz": 14025000, "qsx_hz": 14027000,
    });
    app.call("spots", given);
    let line = heard
        .iter()
        .find(|l| l.starts_with("DX 14025.0 Q6ABC"))
        .unwrap();
    assert!(
        line.contains("14027") || line.to_lowercase().contains("up 2"),
        "{line}"
    );

    // The callsign of the line of the logbook is there already, and what is typed by hand stays.
    app.call("show", json!({"screen": "Receive"}));
    app.look(|s| {
        s.texts.insert(quick_log::LINE, "Q7ABC 59".into());
        s.open_send_spot();
    });
    app.wait(0.2);
    let call = |app: &mut Running| app.look(|s| s.text(cluster::CALL).to_string());
    assert_eq!(call(&mut app), "Q7ABC");
    assert_eq!(app.look(|s| s.screen), Screen::Receive);
    app.look(|s| {
        s.texts.insert(cluster::CALL, "Q8ABC".into());
        s.open_send_spot();
        s.texts.insert(deeds::QSX, "nowhere".into());
        s.send_typed_spot();
    });
    assert_eq!(call(&mut app), "Q8ABC");
    let said = app.look(|s| s.notice.as_ref().unwrap().0.clone());
    assert!(said.contains("nowhere"), "{said}");
    app.look(|s| s.texts.insert(deeds::QSX, String::new()));
    app.look(|s| s.send_typed_spot());
    assert_eq!(call(&mut app), "");

    app.call("spots", json!({"action": "earlier", "call": "Q1DX"}));
    hears(&heard, "sh/dx Q1DX");
}

/// Parks on the Air gets a spot only after the person has seen what is sent.
#[gpui::test]
fn a_park_is_spotted_again(cx: &mut TestAppContext) {
    let (pota, asked) = service(json!([]).to_string());
    let mut app = open(cx, Device::Ipad);
    app.look(|s| s.cluster.servers.pota = pota);
    app.look(|s| {
        let spot = the(s, "Q3ABC");
        s.do_deed(Deed::Park, &spot);
        s.texts.insert(deeds::PARK_COMMENT, "loud".into());
    });
    app.wait(0.5);
    assert!(asked.try_recv().is_err());
    let sent = app.look(|s| s.park_spot().unwrap());
    assert_eq!(
        (sent.spotter.as_str(), sent.comment.as_str()),
        ("Q0ABC", "loud")
    );
    app.look(|s| s.send_to_park().unwrap());
    let request = waits(&mut app, "the spot", |_| asked.try_recv().ok());
    assert!(request.starts_with("POST /spot"), "{request}");
    waits(&mut app, "the answer", |app| {
        app.look(|s| (!s.is_sending_to_park()).then_some(()))
    });
    let said = app.look(|s| s.notice.as_ref().unwrap().0.clone());
    assert!(said.contains("has the spot of Q3ABC"), "{said}");
    assert!(app.look(|s| s.cluster.list.deeds.park.is_none()));

    // Nobody is there.
    app.look(|s| s.cluster.servers.pota = "http://127.0.0.1:1".into());
    let given = json!({"action": "park", "call": "Q3ABC", "comment": "still here"});
    app.call("spots", given);
    waits(&mut app, "the answer", |app| {
        app.look(|s| (!s.is_sending_to_park()).then_some(()))
    });
    let said = app.look(|s| s.notice.as_ref().unwrap().0.clone());
    assert!(said.contains("did not take the spot"), "{said}");
    assert!(app.look(|s| s.park_spot().is_some()));
}

#[gpui::test]
fn own_filters_are_made_changed_and_kept(cx: &mut TestAppContext) {
    let mut app = open(cx, Device::Computer);
    app.look(|s| {
        s.begin_filter(None);
        assert!(s.save_filter().unwrap_err().contains("name"));
        s.texts.insert(filters::TITLE, "hf".into());
        assert!(s.save_filter().unwrap_err().contains("another filter"));
        s.texts.insert(filters::TITLE, "Mine".into());
        s.texts.insert(filters::PATTERN, "/^Q[/".into());
        assert!(s.pattern_problem().is_some() && s.save_filter().is_err());
        s.texts.insert(filters::PATTERN, "/^Q[135]/".into());
        s.texts.insert(filters::FROM, "14".into());
        s.texts.insert(filters::TO, "7".into());
        assert!(s.save_filter().is_err());
        s.texts.insert(filters::TO, "14,35".into());
        s.texts.insert(filters::ZONES, "99".into());
        assert!(s.save_filter().is_err());
        s.texts.insert(filters::ZONES, String::new());
        s.save_filter().unwrap();
        s.use_spot_filter("Mine");
    });
    assert_eq!(calls(&mut app), ["Q3ABC", "Q1DX"]);
    app.look(|s| {
        // The map and the waterfall have the same filter.
        assert_eq!(s.flags(14.1e6, 1e6).len(), 2);
        s.begin_filter(Some("Mine"));
        assert_eq!(s.text(filters::TO), "14.35");
        s.texts.insert(filters::TITLE, "Better".into());
        s.texts.insert(filters::MOST, "1".into());
        s.save_filter().unwrap();
        assert_eq!(s.option(cluster::SET), "Better");
        s.copy_filter("Better");
        s.move_filter("Better 2", true);
        assert_eq!(s.own_filters(), ["Better 2", "Better"]);
    });
    assert_eq!(calls(&mut app), ["Q3ABC"]);

    // To others and back.
    let file = super::home().join("filters.toml");
    app.look(|s| {
        s.write_spot_file(SpotFile::SaveFilters, &file).unwrap();
        for title in ["Better", "Better 2"] {
            s.press_delete_filter(title);
            assert!(s.own_filters().iter().any(|t| t == title));
            s.press_delete_filter(title);
        }
        assert!(s.own_filters().is_empty());
        assert_eq!(s.option(cluster::SET), "All");
        s.read_spot_file(&file).unwrap();
        assert_eq!(s.own_filters().len(), 2);
        s.use_spot_filter("Better");
        std::fs::write(&file, "nonsense [").unwrap();
        assert!(s.read_spot_file(&file).is_err());
    });

    // Another program can do it as well.
    let text = "[[filters]]\ntitle = \"Asia\"\ncontinents = [\"AS\"]\n";
    let state = app.call(
        "spots",
        json!({"action": "save_filter", "filter_text": text}),
    );
    assert!(state["own"].as_str().unwrap().contains("Asia"));
    let state = app.call("spots", json!({"action": "delete_filter", "title": "Asia"}));
    assert!(!state["own"].as_str().unwrap().contains("Asia"));

    app.wait(3.0);
    let mut app = app.start_again(cx);
    app.wait(1.0);
    assert_eq!(app.look(|s| s.option(cluster::SET)), "Better");
    assert_eq!(app.look(|s| s.own_filters().len()), 2);
}

#[gpui::test]
fn the_list_goes_into_a_file(cx: &mut TestAppContext) {
    let mut app = open(cx, Device::Computer);
    let answer = app.call("spots", json!({"action": "save"}));
    assert!(
        answer["result"]
            .as_str()
            .unwrap()
            .starts_with("4 spots saved")
    );
    let file = super::home().join("spots.txt");
    app.look(|s| s.write_spot_file(SpotFile::List, &file).unwrap());
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.lines().count() == 5 && text.contains('\t'), "{text}");
    app.look(Station::copy_spots);
    app.wait(0.1);
    let copied = app.cx.read_from_clipboard().and_then(|c| c.text()).unwrap();
    assert!(copied.contains("Q5ABC"));
}

/// With as many spots as the list can have, a picture still comes at once.
#[gpui::test]
fn ten_thousand_spots_are_drawn_quickly(cx: &mut TestAppContext) {
    let mut app = open(cx, Device::Computer);
    app.look(|s| {
        for i in 0..10_000u32 {
            let letter = |n: u32| char::from(b'A' + (n % 26) as u8);
            let call = format!(
                "Q{}{}{}{}",
                i % 10,
                letter(i / 10),
                letter(i / 260),
                letter(i / 6760)
            );
            let khz = 14000.0 + f64::from(i % 3400) / 10.0;
            let mut one = spot(&format!("Q2XYZ: {khz:.1} {call} CW"));
            one.time -= f64::from(i % 1000);
            s.cluster.spots.add(one, now());
        }
    });
    let count = calls(&mut app).len();
    assert!(count > 9_000, "{count}");
    for column in [Column::Ago, Column::Country, Column::Distance] {
        app.look(|s| s.sort_spots_by(column));
        app.wait(0.1);
    }
    let (mut rows, first) = app.look(|s| {
        s.sort_spots_by(Column::Bearing);
        let begun = Instant::now();
        (s.spot_rows(), begun.elapsed())
    });
    let begun = Instant::now();
    let mut made = 0;
    for _ in 0..100 {
        let next = app.look(|s| s.spot_rows());
        made += usize::from(!std::rc::Rc::ptr_eq(&next, &rows));
        rows = next;
    }
    // Their age makes a new list every few seconds, which may be just now.
    assert!(made < 5, "{made}");
    let kept = begun.elapsed() / 100;
    let begun = Instant::now();
    app.wait(1.0);
    println!(
        "choosing {first:?}, again {kept:?}, a second of pictures {:?}",
        begun.elapsed()
    );
    // Generous, because the computer may have a lot to do.
    assert!(first < Duration::from_secs(2), "{first:?}");
    assert!(kept < Duration::from_millis(20), "{kept:?}");
}

/// Everything around the list, on every device.
fn around(app: &mut Running, mut each: impl FnMut(&mut Running, &str)) {
    let parts = [
        SpotPart::Filters,
        SpotPart::Columns,
        SpotPart::Earlier,
        SpotPart::Park,
        SpotPart::Send,
        SpotPart::Chosen,
    ];
    let start = |s: &mut Station, part: Option<SpotPart>| {
        s.dialog = None;
        s.show(Screen::Spots);
        if s.cluster.spots.of("Q3ABC").is_empty() {
            for text in SOME {
                s.cluster.spots.add(spot(text), now());
            }
        }
        let spot = the(s, "Q3ABC");
        s.choose_spot(&spot);
        s.cluster.list.deeds.earlier = Some("Q3ABC".into());
        s.cluster.list.deeds.park = Some(spot);
        if let Some(part) = part {
            s.open_spot_part(part);
        }
    };
    for part in parts {
        app.look(|s| start(s, Some(part)));
        each(app, &format!("{part:?}"));
        if part == SpotPart::Filters {
            app.look(|s| {
                start(s, Some(part));
                s.begin_filter(None);
                s.texts.insert(filters::COUNTRY, "Germ".into());
                s.draft(|f| f.countries.push("DL".into()));
            });
            each(app, "a filter");
            app.look(Station::leave_filter);
        }
    }
    app.look(|s| {
        start(s, None);
        let spot = the(s, "Q3ABC");
        s.open_spot_menu(&spot, point(px(400.0), px(300.0)));
    });
    each(app, "the menu");
    app.look(|s| {
        s.cluster.list.menu = None;
        for switch in [list::BELOW_LISTEN, list::BELOW_LOG] {
            if !s.is_on(switch) {
                s.toggle(switch);
            }
        }
        s.show(Screen::Receive);
    });
    each(app, "below the waterfall");
    app.look(|s| s.show(Screen::Logbook));
    each(app, "below the logbook");
}

#[gpui::test]
fn everything_around_the_list_can_be_pressed(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = open(cx, device);
        app.look(|s| {
            s.load_filters("[[filters]]\ntitle = \"Mine\"\n[[filters]]\ntitle = \"Other\"\n");
        });
        around(&mut app, |app, _| {
            let (screen, sheet) = app.look(|s| (s.screen, s.tablet.sheet));
            let draft = app.look(|s| s.cluster.list.own.draft.is_some());
            app.press(83, |s| {
                s.dialog = None;
                if s.phone.on {
                    return;
                }
                s.show(screen);
                s.tablet.sheet = sheet;
                if draft && s.cluster.list.own.draft.is_none() {
                    s.begin_filter(None);
                }
            });
            app.look(|s| s.cluster.list.menu = None);
        });
    }
}

#[gpui::test]
fn the_list_speaks_other_languages(cx: &mut TestAppContext) {
    const SAME: &[&str] = &["DX cluster", "Data provided by HamQTH.com"];
    let mut missing: Vec<String> = Vec::new();
    for language in ["Deutsch", "Türkçe"] {
        for device in Device::ALL {
            let mut app = open(cx, device);
            let values =
                json!({"Language": language, "Show info buttons": true, "Turn the rotator": true});
            for (name, value) in values.as_object().unwrap() {
                let _ = app.try_call("set", json!({"values": {name: value}}));
            }
            app.look(|s| {
                s.load_filters("[[filters]]\ntitle = \"Mine\"\n");
                while let Some(column) = s.other_columns().first().copied() {
                    s.add_column(column);
                }
            });
            tests::missed();
            around(&mut app, |app, _| app.wait(0.2));
            let all = [list::HELP, filters::HELP, deeds::HELP].concat();
            app.look(|_| {
                for (name, text) in all {
                    words::t(name);
                    words::t(text);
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

#[gpui::test]
fn other_programs_hear_more_about_a_spot(cx: &mut TestAppContext) {
    let mut app = open(cx, Device::Computer);
    let state = app.call("spots", json!({"filter": "CW"}));
    let all = state["spots"].as_array().unwrap();
    assert_eq!(all.len(), 1);
    assert_eq!(all[0]["details"]["listens_hz"], 14.027e6);
    app.call("spots", json!({"filter": "All"}));
    let text = app.call("spots", json!({"action": "list_text"}));
    assert!(text["text"].as_str().unwrap().contains("Q5ABC"));
    app.call("spots", json!({"action": "remove", "call": "Q5ABC"}));
    let gone: Value = app.call("spots", json!({}));
    assert_eq!(gone["known"], 3);
}

/// The lists of members and the callbook know more about a station than its spot says.
#[gpui::test]
fn members_and_states_come_into_the_list(cx: &mut TestAppContext) {
    let mut app = open(cx, Device::Computer);
    let state = |s: &Station, call: &str| s.facts(&the(s, call)).state.clone();
    let (users, _asked) = service("Q1DX,2026-01-02,10:00:00\r\n".into());
    app.look(|s| {
        let spot = the(s, "Q1DX");
        assert_eq!(s.is_member(&s.facts(&spot), Member::Lotw), None);
        s.members.server = Some(users);
        s.load_roll(perfect_sdr_entity::Roster::Lotw).unwrap();
    });
    waits(&mut app, "the list", |app| {
        let is_in = app.look(|s| s.is_member(&s.facts(&the(s, "Q1DX")), Member::Lotw));
        is_in.filter(|m| *m)
    });
    app.look(|s| {
        assert_eq!(
            s.is_member(&s.facts(&the(s, "Q5ABC")), Member::Lotw),
            Some(false)
        );
        assert!(!s.lists_not_here().contains(&"LoTW"));
        s.load_filters("[[filters]]\ntitle = \"Users\"\nmembers = \"LoTW\"\n");
        s.use_spot_filter("Users");
    });
    assert_eq!(calls(&mut app), ["Q1DX"]);

    assert_eq!(app.look(|s| state(s, "Q1DX")), "");
    let answer = r#"{"callsign":"Q1DX","nick":"Eva","region":{"usState":"MA"}}"#;
    let (callbook, _asked) = service(answer.into());
    app.look(|s| s.lookup.server = Some(callbook));
    app.call("set", json!({"values": {"HamQTH key": "hqk_secret"}}));
    app.call("lookup", json!({"callbooks": "HamQTH"}));
    app.call("lookup", json!({"callsign": "Q1DX"}));
    waits(&mut app, "the state", |app| {
        Some(app.look(|s| state(s, "Q1DX"))).filter(|s| s == "MA")
    });
    let new = app.look(|s| s.facts(&the(s, "Q1DX")).new);
    assert!(new.has(Thing::State, Level::Ever));
}
