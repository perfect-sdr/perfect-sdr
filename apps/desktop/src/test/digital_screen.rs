// SPDX-License-Identifier: MPL-2.0

//! The Digital screen: several tabs and places at once, the choice of the mode, favorites, and what was sent.

use gpui::TestAppContext;
use perfect_sdr_dsp::digital;
use serde_json::json;

use super::digital::{radio, read};
use super::{Device, Running};
use crate::digital::families::FAVORITES;
use crate::digital::log::Who;
use crate::digital::parts::{Page, Side};
use crate::digital::text::WORD_MENU;
use crate::digital::water::{CENTER_MENU, PLACE_MENU};
use crate::digital::{CW, MODE};
use crate::station::{Mode, Popup, Screen};

const FIRST: f64 = 145.2015e6;

fn connected(cx: &mut TestAppContext, device: Device) -> Running {
    let signal =
        |mode: &str, text: &str| digital::signal(digital::Mode::from_label(mode).unwrap(), text);
    let address = radio(vec![
        (FIRST, signal("PSK125", "CQ CQ de Q1ABC Q1ABC k")),
        (
            FIRST + 600.0,
            signal("PSK125", "Q2XYZ de Q3AAA name is Ada"),
        ),
        (FIRST + 6e3, signal("RTTY 75", "RYRY CQ DE Q5RTT Q5RTT K ")),
    ]);
    let mut app = Running::start(cx, device);
    app.call("radio", json!({"action": "connect", "radio": address}));
    app.call("radio", json!({"center_hz": 145e6}));
    app.look(|s| s.show(Screen::Digital));
    app.wait(0.1);
    let dial = FIRST - 1_500.0;
    app.call("receiver", json!({"frequency_hz": dial, "mode": "USB"}));
    app.call("digital", json!({"mode": "PSK125"}));
    app
}

#[gpui::test]
fn reads_several_places_and_tabs_at_once(cx: &mut TestAppContext) {
    for device in [Device::Computer, Device::Iphone] {
        let mut app = connected(cx, device);
        app.call("digital", json!({"place": "A", "signal_hz": FIRST + 600.0}));
        // The second tab has a mode and a frequency of its own.
        app.call("digital", json!({"action": "new_tab"}));
        app.call("digital", json!({"mode": "RTTY 75"}));
        let second = app.call("digital", json!({"signal_hz": FIRST + 6e3}));
        assert_eq!(second["tab"], 2);
        let words = |r: &serde_json::Value, tab: usize, place: usize| {
            let place = &r["tabs"][tab]["places"][place];
            place["text"].as_str().unwrap_or_default().to_string()
        };
        let all = read(&mut app, |r| {
            words(r, 0, 0).contains("Q1ABC")
                && words(r, 0, 1).contains("Ada")
                && words(r, 1, 0).contains("Q5RTT")
        });
        assert_eq!(all["tabs"][0]["mode"], "PSK125");
        assert_eq!(all["tabs"][0]["places"][0]["signal_hz"], FIRST);
        // Back in the first tab its frequency is there again.
        let first = app.call("digital", json!({"tab": 1}));
        assert_eq!(
            (first["mode"].as_str(), &first["signal_hz"]),
            (Some("PSK125"), &json!(FIRST))
        );
        let dial = first["dial_hz"].as_f64().unwrap();
        assert!((300.0..=2_700.0).contains(&(FIRST - dial)), "{dial}");
        // The whole band is read beside the places.
        app.call("digital", json!({"whole_band": true}));
        let band = read(&mut app, |r| {
            r["signals"].as_array().is_some_and(|s| s.len() == 2)
        });
        assert!(!band["text"].as_str().unwrap().is_empty());
        for page in Page::ALL {
            app.look(|s| s.digital.page = page);
            app.wait(0.1);
        }
        app.call("digital", json!({"action": "close_tab"}));
        assert_eq!(
            app.look(|s| (s.digital.tabs.all.len(), s.option(MODE))),
            (1, "RTTY 75")
        );
        assert!(app.try_call("digital", json!({"tab": 2})).is_err());
    }
}

#[gpui::test]
fn the_mode_and_the_receiver_go_together(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.look(|s| s.show(Screen::Digital));
    app.wait(0.1);
    let mode = |app: &mut Running| app.look(|s| s.receiver().map(|r| (r.mode, r.frequency)));
    app.look(|s| {
        s.choose_digital("PSK31", false);
        s.go_to_usual(14.07e6);
    });
    app.wait(0.1);
    assert_eq!(mode(&mut app), Some((Mode::Usb, 14.07e6)));
    // The station that was read is on the dial then.
    app.look(|s| s.choose_digital(CW, false));
    app.wait(0.1);
    assert_eq!(mode(&mut app), Some((Mode::Cw, 14.0715e6)));
    app.look(|s| s.set_mode(Mode::Usb));
    app.wait(0.1);
    assert_eq!(app.look(|s| s.option(MODE)), "PSK31");
    app.look(|s| s.set_mode(Mode::Cw));
    app.wait(0.1);
    assert_eq!(app.look(|s| s.option(MODE)), CW);
    app.call("digital", json!({"mode": "Packet 1200, APRS"}));
    assert_eq!(mode(&mut app).unwrap().0, Mode::Nfm);

    app.look(|s| {
        s.choose_digital("PSK31", false);
        s.go_to_usual(14.07e6);
        s.go_to_signal(14.0725e6);
        s.center_signal(1_000.0);
    });
    assert_eq!(mode(&mut app).unwrap().1, 14.0715e6);
    assert_eq!(app.look(|s| s.signal_place(0, 0)), Some(14.0725e6));
    app.look(|s| s.shift_dial(-500.0));
    assert_eq!(mode(&mut app).unwrap().1, 14.071e6);
    app.look(|s| s.nudge_place(-10.0));
    assert_eq!(app.look(|s| s.signal_place(0, 0)), Some(14.07249e6));
}

#[gpui::test]
fn favorites_and_tabs_are_there_after_a_start(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.look(|s| {
        s.show(Screen::Digital);
        s.choose_digital("Olivia 8/250", false);
        s.go_to_usual(7.0385e6);
        s.toggle_favorite();
        s.star_mode("THOR 16");
        s.add_digital_tab();
    });
    app.wait(0.1);
    app.look(|s| s.choose_digital("RTTY 45", true));
    // The open tab is noted when it is left.
    app.look(|s| s.open_digital_tab(0));
    app.wait(3.0);
    let mut app = app.start_again(cx);
    app.look(|s| {
        assert_eq!(s.text(FAVORITES), "7038500 Olivia 8/250");
        assert_eq!(s.digital_favorites()[0].label(), "7.0385 Olivia 8/250");
        let modes: Vec<_> = (0..s.digital.tabs.all.len())
            .map(|n| s.mode_of_tab(n))
            .collect();
        assert_eq!(modes, [("Olivia 8/250", false), ("RTTY 45", true)]);
    });
}

#[gpui::test]
fn own_text_stands_between_what_was_read(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.look(|s| {
        s.show(Screen::Digital);
        s.choose_digital("PSK125", false);
        s.go_to_usual(14.07e6);
    });
    app.wait(0.1);
    app.call("digital", json!({"send": "q1abc de q2xyz"}));
    app.wait(0.5);
    let sent = app.look(|s| {
        let log = &s.digital.tabs.chosen().log;
        let line = log.lines.iter().find(|l| l.who == Who::Sent);
        line.map(|l| l.text.clone())
    });
    assert_eq!(sent.as_deref(), Some("q1abc de q2xyz"));
    app.call("digital", json!({"stop": true}));
}

/// Every list of the screen can be opened in every layout.
#[gpui::test]
fn the_lists_open_over_the_screen(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = Running::start(cx, device);
        app.look(|s| {
            s.show(Screen::Digital);
            s.choose_digital("PSK31", false);
            s.go_to_usual(14.07e6);
            s.read_band(true);
            s.show_digital_side(Side::Signals);
        });
        app.wait(1.0);
        for name in [PLACE_MENU, CENTER_MENU, WORD_MENU] {
            app.look(|s| {
                s.popup = Some(Popup {
                    name,
                    position: gpui::point(gpui::px(100.0), gpui::px(100.0)),
                })
            });
            app.wait(0.1);
            assert!(app.look(|s| s.popup.take().is_some()), "{name}");
        }
    }
}

#[gpui::test]
fn digital_reading_can_pause_and_resume_without_retuning(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = Running::start(cx, device);
        app.look(|s| s.show(Screen::Digital));
        app.listen();
        for mode in ["PSK31", CW, "Packet 1200, APRS"] {
            app.look(|s| s.choose_digital(mode, false));
            app.wait(0.25);
            let tuning =
                |app: &mut Running| app.look(|s| s.receiver().map(|r| (r.mode, r.frequency)));
            let before = tuning(&mut app);
            assert!(app.look(|s| s.reads_digital()));
            assert!(
                app.names().iter().any(|name| name == "Stop"),
                "{device:?}, {mode}"
            );
            app.look(|s| s.toggle_digital_reading());
            app.wait(0.25);
            assert!(!app.look(|s| s.reads_digital()));
            assert!(
                app.names().iter().any(|name| name == "Read"),
                "{device:?}, {mode}"
            );
            assert_eq!(app.look(|s| s.digital_status()), "Stopped");
            app.look(|s| s.toggle_digital_reading());
            app.wait(0.25);
            assert!(app.look(|s| s.reads_digital()));
            assert_eq!(before, tuning(&mut app));
            app.look(|s| s.toggle_digital_reading());
        }
        app.look(|s| s.show(Screen::Receive));
        app.wait(0.25);
        app.look(|s| s.show(Screen::Digital));
        app.wait(0.25);
        assert!(app.look(|s| s.reads_digital()));
    }
}

#[gpui::test]
fn the_digital_reader_keeps_the_log_when_stopped(cx: &mut TestAppContext) {
    let mut app = connected(cx, Device::Computer);
    read(&mut app, |r| {
        r["tabs"][0]["places"][0]["text"]
            .as_str()
            .is_some_and(|s| s.contains("Q1ABC"))
    });
    app.look(|s| s.toggle_digital_reading());
    app.wait(0.3);
    let stopped = app.call("digital", json!({}));
    assert_eq!(stopped["on"], false);
    app.wait(1.0);
    assert_eq!(stopped["tabs"], app.call("digital", json!({}))["tabs"]);
    app.look(|s| s.toggle_digital_reading());
    app.wait(0.2);
    assert_eq!(app.call("digital", json!({}))["on"], true);
}
