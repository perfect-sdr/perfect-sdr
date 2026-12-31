// SPDX-License-Identifier: MPL-2.0

//! The calendar in the whole app: appointments, what they do when their time comes, and files of other calendars.

use gpui::TestAppContext;
use jiff::tz::TimeZone;
use serde_json::{Value, json};

use super::transceiver::{self, has};
use super::{Device, Running};
use crate::calendar::when;
use crate::calendar::{ACTS, What};
use crate::station::{Screen, clock_at, date_at, now};
use crate::transceiver::send::ALLOWED;

/// Date and time of an appointment that began in this minute.
fn just_now() -> (String, String) {
    // Not at the very end of a minute, so that it is not over before it is looked at.
    (date_at(now()), clock_at(now())[..5].to_string())
}

fn add(app: &mut Running, title: &str, more: Value) -> Value {
    let (date, time) = just_now();
    let mut wish = json!({"action": "add", "title": title, "date": date, "time": time});
    for (name, value) in more.as_object().unwrap() {
        wish[name] = value.clone();
    }
    app.call("calendar", wish)
}

/// Lets the time of what began in this minute come once more.
fn come(app: &mut Running) {
    app.look(|s| s.calendar.last = now() - 70.0);
    app.wait(0.3);
}

fn uid(state: &Value, title: &str) -> String {
    let all = state["appointments"].as_array().unwrap();
    let one = all.iter().find(|a| a["title"] == title);
    one.expect(title)["uid"].as_str().unwrap().into()
}

#[gpui::test]
fn appointments_are_kept(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let state = app.call(
        "calendar",
        json!({"action": "add", "title": "Net", "date": "2090-01-02", "time": "19:30", "repeat": "Weekly",
            "remind": "1 h before", "note": "Bring news", "minutes": 45}),
    );
    let net = &state["appointments"][0];
    assert_eq!(
        (
            &net["repeat"],
            &net["remind_minutes_before"],
            &net["minutes"]
        ),
        (&json!("Weekly"), &json!(60), &json!(45)),
        "{net}"
    );
    assert_eq!(net["next"], "2090-01-02T19:30:00Z");
    assert_eq!(state["coming"], json!([]));

    // Only what is given changes.
    let id = uid(&state, "Net");
    let state = app.call(
        "calendar",
        json!({"action": "change", "uid": id, "time": "20:00", "repeat": "Chosen days", "days": "Tu, Th"}),
    );
    let net = &state["appointments"][0];
    assert_eq!(
        (&net["title"], &net["note"]),
        (&json!("Net"), &json!("Bring news"))
    );
    // The second is a Monday.
    assert_eq!(net["next"], "2090-01-03T20:00:00Z", "{net}");
    assert_eq!(net["repeat"], "Chosen days");

    for wrong in [
        json!({"action": "add", "title": "", "date": "2090-01-02", "time": "10:00"}),
        json!({"action": "add", "title": "X", "date": "2090-02-30", "time": "10:00"}),
        json!({"action": "add", "title": "X", "date": "2090-02-01", "time": "25:00"}),
        json!({"action": "add", "title": "X", "date": "2001-02-01", "time": "10:00"}),
        json!({"action": "add", "title": "X", "date": "2090-02-01", "time": "10:00", "tune": "Receiver", "frequency_hz": 1}),
        json!({"action": "add", "title": "X", "date": "2090-02-01", "time": "10:00", "repeat": "Daily", "until": "2089-01-01"}),
        json!({"action": "add", "title": "X", "date": "2090-02-01", "time": "10:00", "days": "Xx"}),
        json!({"action": "change", "uid": "none"}),
        json!({"action": "delete", "uid": "none"}),
        json!({"action": "import", "ics": "nothing"}),
        json!({"action": "dance"}),
    ] {
        assert!(app.try_call("calendar", wrong.clone()).is_err(), "{wrong}");
        assert!(app.look(|s| s.calendar.form.is_none()), "{wrong}");
    }

    let mut app = app.start_again(cx);
    let state = app.call("calendar", json!({}));
    assert_eq!(state["appointments"].as_array().unwrap().len(), 1);
    let state = app.call("calendar", json!({"action": "delete", "uid": id}));
    assert_eq!(state["appointments"], json!([]));
}

#[gpui::test]
fn local_time_is_that_of_the_place(cx: &mut TestAppContext) {
    when::HERE.set(TimeZone::get("Europe/Istanbul").ok());
    let mut app = Running::start(cx, Device::Computer);
    let state = app.call(
        "calendar",
        json!({"action": "add", "title": "Early", "date": "2090-01-02", "time": "01:30", "zone": "Local"}),
    );
    assert_eq!(state["appointments"][0]["next"], "2090-01-01T22:30:00Z");
    when::HERE.set(None);
}

#[gpui::test]
fn it_reminds_and_tunes(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.call("receiver", json!({"frequency_hz": 145.5e6, "mode": "NFM"}));
    let deeds = json!({"minutes": 30, "remind": "At the start", "tune": "Receiver", "frequency_hz": 14.25e6, "mode": "USB",
        "screen": "Logbook"});
    add(&mut app, "Net", deeds);
    let tuned = |app: &mut Running| {
        app.look(|s| {
            let rx = &s.receivers[s.selected_on(Screen::Receive)];
            (rx.frequency, rx.mode.label())
        })
    };
    assert_eq!(tuned(&mut app), (145.5e6, "NFM"));
    app.look(|s| s.watch.news.clear());
    app.look(|s| s.calendar.last = now() - 70.0);
    app.look(|s| s.follow_calendar());
    let told = app.look(|s| {
        s.watch
            .news
            .iter()
            .map(|n| n.title.to_string())
            .collect::<Vec<_>>()
    });
    assert_eq!(told, ["Net"]);
    assert_eq!(tuned(&mut app), (14.25e6, "USB"));
    assert_eq!(app.look(|s| s.screen), Screen::Logbook);

    // The same second does not come twice, and a locked frequency stays.
    app.call("receiver", json!({"frequency_hz": 145.5e6, "mode": "NFM"}));
    app.wait(3.0);
    assert_eq!(tuned(&mut app), (145.5e6, "NFM"));
    app.call("set", json!({"values": {"Frequency lock": true}}));
    come(&mut app);
    assert_eq!(tuned(&mut app).0, 145.5e6);
}

#[gpui::test]
fn it_reminds_before(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let start = now() + 600.0;
    let (date, time) = (date_at(start), clock_at(start)[..5].to_string());
    add(
        &mut app,
        "Contest",
        json!({"date": date, "time": time, "remind": "10 min before"}),
    );
    app.look(|s| s.watch.news.clear());
    app.look(|s| {
        s.calendar.last = now() - 70.0;
        s.follow_calendar();
    });
    let told = app.look(|s| {
        s.watch
            .news
            .iter()
            .map(|n| n.body.to_string())
            .collect::<Vec<_>>()
    });
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(
        told[0].starts_with(&time) && told[0].contains("min"),
        "{told:?}"
    );
    // What was missed while the computer slept is told, and not done.
    add(
        &mut app,
        "Slept",
        json!({"minutes": 600, "screen": "Logbook", "date": date_at(now() - 3600.0),
            "time": clock_at(now() - 3600.0)[..5].to_string()}),
    );
    app.call("show", json!({"screen": "Receive"}));
    app.look(|s| {
        s.calendar.last = now() - 7200.0;
        s.follow_calendar();
    });
    assert_eq!(app.look(|s| s.screen), Screen::Receive);
    let notice = app.look(|s| s.notice.clone().unwrap().0);
    assert!(notice.starts_with("Missed: Slept"), "{notice}");
}

#[gpui::test]
fn a_macro_that_transmits_is_held_back(cx: &mut TestAppContext) {
    let (mut app, told) = transceiver::connected(cx);
    for (name, command) in [("Low power", "PC005;"), ("Key", "TX;")] {
        app.call(
            "transceiver",
            json!({"action": "save_macro", "macro": name, "command": command}),
        );
    }
    let state = add(
        &mut app,
        "Bad",
        json!({"minutes": 30, "macro": "Key", "tune": "Transceiver", "frequency_hz": 14.1e6}),
    );
    let bad = uid(&state, "Bad");
    come(&mut app);
    transceiver::until(&mut app, "tuned", |s| s["frequency_hz"] == 14.1e6);
    app.call("calendar", json!({"action": "delete", "uid": bad}));
    add(
        &mut app,
        "Good",
        json!({"minutes": 30, "macro": "low power"}),
    );
    come(&mut app);
    transceiver::until(&mut app, "macro", |_| has(&told, "PC005"));
    // Commands go out one after the other, so the first would have been there before.
    assert!(!has(&told, "TX"));
    assert!(!app.look(|s| s.is_on(ALLOWED)));
    // An appointment cannot allow it either.
    let set = app.try_call("set", json!({"values": {ALLOWED: true}}));
    assert!(set.is_err());
}

/// A contest of another calendar, with a rule and with something that it wants to do.
const FILE: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:contest@example\r\n\
    DTSTART:20900104T000000Z\r\nDTEND:20900105T000000Z\r\nRRULE:FREQ=YEARLY\r\nSUMMARY:Example Contest\\, CW\r\n\
    END:VEVENT\r\nBEGIN:VEVENT\r\nUID:odd@example\r\nDTSTART;TZID=Europe/Berlin:20900701T200000\r\n\
    DURATION:PT1H\r\nSUMMARY:Odd\r\nX-PERFECT-SDR-MACRO:Key\r\nX-PERFECT-SDR-SCREEN:Logbook\r\nEND:VEVENT\r\n\
    END:VCALENDAR\r\n";

#[gpui::test]
fn files_are_exchanged(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let state = app.call("calendar", json!({"action": "import", "ics": FILE}));
    assert_eq!(state["done"], "2 appointments added, 0 changed");
    let all = state["appointments"].as_array().unwrap();
    assert_eq!(
        (&all[0]["title"], &all[0]["minutes"], &all[0]["acts"]),
        (&json!("Example Contest, CW"), &json!(1440), &json!(true))
    );
    assert_eq!(all[1]["next"], "2090-07-01T18:00:00Z");
    // What a file wants to do has to be looked at first.
    assert_eq!(
        (&all[1]["acts"], &all[1]["macro"]),
        (&json!(false), &json!("Key"))
    );
    app.look(|s| s.edit_appointment("odd@example"));
    assert!(!app.look(|s| s.is_on(ACTS)));
    app.look(|s| s.toggle(ACTS));
    app.look(|s| s.save_appointment());
    let state = app.call("calendar", json!({"action": "import", "ics": FILE}));
    assert_eq!(state["done"], "0 appointments added, 2 changed");
    assert_eq!(state["appointments"][1]["acts"], false);

    // Written and read again it is the same.
    let before = state["appointments"].clone();
    let file = app.call("calendar", json!({"action": "export"}));
    let path = app.look(|s| s.exported_calendar()).unwrap();
    assert!(path.starts_with(&app.home), "{path:?}");
    let written = std::fs::read_to_string(&path).unwrap();
    assert_eq!(
        written.matches("BEGIN:VEVENT").count(),
        file["ics"]
            .as_str()
            .unwrap()
            .matches("BEGIN:VEVENT")
            .count()
    );
    for id in ["contest@example", "odd@example"] {
        app.call("calendar", json!({"action": "delete", "uid": id}));
    }
    app.look(|s| s.import_calendar_file(&path)).unwrap();
    assert_eq!(app.call("calendar", json!({}))["appointments"], before);
}

#[gpui::test]
fn everything_planned_is_in_one_view(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.call("set", json!({"values": {"Grid locator": "KN41"}}));
    let start = now() + 7200.0;
    app.call(
        "schedule",
        json!({"action": "add", "date": date_at(start), "time": clock_at(start)[..5].to_string(), "minutes": 5,
            "frequency_hz": 145.5e6, "mode": "NFM", "repeat": "Daily"}),
    );
    add(&mut app, "Net", json!({"minutes": 60, "repeat": "Daily"}));
    app.wait(1.5);
    let pass = app.look(|s| {
        s.sky.hurry(now());
        let mut all = s.sky.passes(now());
        all.find(|p| p.rise > now() + 60.0).map(|p| p.number)
    });
    let pass = pass.expect("no satellite comes");
    app.call("satellite", json!({"pass": pass, "record": true}));
    let state = app.call("calendar", json!({"days_ahead": 3}));
    let kinds: Vec<&str> = state["coming"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["kind"].as_str().unwrap())
        .collect();
    assert_eq!(
        kinds.iter().filter(|k| **k == "planned recording").count(),
        3
    );
    assert!(kinds.iter().filter(|k| **k == "appointment").count() >= 3);
    assert!(kinds.contains(&"satellite pass"), "{state:#}");
    let passes = app.look(|s| s.happenings(now(), now() + 86_400.0));
    assert!(passes.iter().any(|h| matches!(h.what, What::Pass(_))));
}

#[gpui::test]
fn the_empty_agenda_offers_one_of_each_action(cx: &mut TestAppContext) {
    for device in [Device::Computer, Device::Ipad] {
        let mut app = Running::start(cx, device);
        app.call("show", json!({"screen": "Calendar"}));
        app.wait(0.2);
        app.listen();
        let nodes = app.heard();
        for action in ["New appointment", "Import calendar (.ics)", "Export"] {
            let count = nodes
                .iter()
                .filter(|n| n.role == "Button" && n.name == action)
                .count();
            assert_eq!(count, 1, "{device:?}: {action}");
        }
        app.tab_to("New appointment");
        app.tap("enter");
        assert!(app.look(|s| s.calendar.form.is_some()));
        assert!(
            !app.heard()
                .iter()
                .any(|n| n.name == "Import calendar (.ics)")
        );
    }
}

#[gpui::test]
fn the_page_works_on_every_device(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = Running::start(cx, device);
        app.listen();
        for view in ["List", "Month"] {
            // Pressing everything may have deleted it, or left the form open.
            app.look(|s| s.calendar.form = None);
            add(
                &mut app,
                "Evening net",
                json!({"minutes": 60, "repeat": "Daily"}),
            );
            app.call("set", json!({"values": {"Calendar view": view}}));
            app.call("show", json!({"screen": "Calendar", "window": "none"}));
            app.look(|s| s.show_today());
            app.wait(0.1);
            let heard = app.heard();
            let there = heard.iter().any(|n| n.name.contains("Evening net"));
            let names: Vec<_> = heard
                .iter()
                .map(|n| &n.name)
                .filter(|n| !n.is_empty())
                .collect();
            assert!(there, "{device:?} {view}: {names:?}");
            app.press(37, |s| s.show(Screen::Calendar));
        }
        // The form, with everything in it.
        app.call("show", json!({"screen": "Calendar", "window": "none"}));
        app.look(|s| {
            s.new_appointment();
            s.set_option("Appointment repeat", "Chosen days");
            s.set_option("Appointment tunes", "Both");
        });
        app.wait(0.1);
        app.press(37, |s| {
            s.show(Screen::Calendar);
            if s.calendar.form.is_none() {
                s.new_appointment();
            }
        });
    }
}
