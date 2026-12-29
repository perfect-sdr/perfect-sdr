// SPDX-License-Identifier: MPL-2.0

//! The contact guide in the whole app: its window, its pages and what it counts.

use gpui::TestAppContext;
use serde_json::json;

use super::{Device, Running};
use crate::contact_guide::{At, CONFIRM, COUNTS, KINDS};
use crate::station::{Screen, date_at, now};
use crate::windows::Module;
use perfect_sdr_logbook::Contact as Entry;

#[gpui::test]
fn opens_beside_the_rest(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let before = app.look(|s| s.screen);
    app.look(|s| s.open_contact_guide());
    app.wait(0.3);
    let (out, screen) = app.look(|s| (s.is_out(Module::Guide), s.screen));
    assert!(out, "it has a window of its own");
    assert_eq!(screen, before, "and the screen stays");
    // Once more brings it to the front, and does not close it.
    app.look(|s| s.open_contact_guide());
    app.wait(0.3);
    assert!(app.look(|s| s.is_out(Module::Guide)));
}

#[gpui::test]
fn is_a_page_on_an_ipad(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Ipad);
    app.look(|s| s.open_contact_guide());
    app.wait(0.3);
    let (out, screen) = app.look(|s| (s.is_out(Module::Guide), s.screen));
    assert_eq!((out, screen), (false, Screen::Guide));
}

#[gpui::test]
fn says_the_own_callsign(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.look(|s| {
        s.texts.insert("Callsign", "Q2XYZ".into());
        s.texts.insert("Quick entry", "Q3DEF".into());
    });
    let page = app.call("contact_guide", json!({"page": "FT8 and FT4"}));
    let says = |i: usize| page["steps"][i]["says"].as_str().unwrap().to_string();
    assert!(says(1).starts_with("CQ Q2XYZ "), "{page}");
    assert_eq!(says(2), "Q2XYZ Q3DEF JO62");
    assert_eq!(page["steps"][5]["counts_from_here"], true);
    let answering = app.call(
        "contact_guide",
        json!({"page": "Voice (SSB)", "role": "I am answering", "show": true}),
    );
    assert_eq!(
        answering["steps"][1]["says"],
        "Quebec Two X-ray Yankee Zulu"
    );
    assert_eq!(app.look(|s| s.contact_guide.at), At::Kind(0, 1));
    let all = app.call("contact_guide", json!({}));
    assert_eq!(all["pages"].as_array().unwrap().len(), KINDS.len());
}

#[gpui::test]
fn counts_the_park(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let mut log = |call: &str, band: &str, date: String| {
        app.look(|s| {
            let mut entry = Entry::default();
            for (name, value) in [
                ("CALL", call),
                ("BAND", band),
                ("MODE", "SSB"),
                ("QSO_DATE", &date.replace('-', "")),
                ("TIME_ON", "0000"),
                ("MY_SIG", "POTA"),
                ("MY_SIG_INFO", "US-0001"),
            ] {
                entry.set(name, value);
            }
            s.save_entry(&format!("{call} {band} {date}"), entry)
                .unwrap();
        });
    };
    let today = date_at(now());
    log("Q1ABC", "20M", today.clone());
    log("Q2ABC", "20M", today.clone());
    log("Q1ABC", "40M", today);
    log("Q3ABC", "20M", "2020-01-01".into());
    let page = app.call(
        "contact_guide",
        json!({"page": "Park (POTA)", "role": "I am in the park"}),
    );
    let progress = &page["progress"];
    assert_eq!(
        (&progress["reference"], &progress["contacts_today"]),
        (&json!("US-0001"), &json!(3)),
        "{progress}"
    );
}

#[gpui::test]
fn every_page_can_be_seen_and_pressed(cx: &mut TestAppContext) {
    for device in [Device::Computer, Device::Ipad, Device::Iphone] {
        let mut app = Running::start(cx, device);
        app.listen();
        let kinds = KINDS.iter().enumerate();
        let kinds = kinds.flat_map(|(i, k)| (0..k.roles.len()).map(move |r| At::Kind(i, r)));
        for at in [At::Counts, At::Confirm].into_iter().chain(kinds) {
            app.look(|s| {
                s.show(Screen::Guide);
                s.show_in_guide(at);
            });
            app.wait(0.1);
            let name = match at {
                At::Counts => COUNTS,
                At::Confirm => CONFIRM,
                At::Kind(kind, _) => KINDS[kind].name,
            };
            let heard = app.heard();
            let chosen = heard.iter().any(|n| n.name == name && n.on == Some(true));
            assert!(chosen, "{device:?} {at:?}");
        }
        app.press(37, |s| {
            s.put_back(Module::Guide);
            s.show(Screen::Guide);
        });
    }
}
