// SPDX-License-Identifier: MPL-2.0

//! Adding a radio: the page opens over the screen one is on, asks where the radio is, and leads back.

use gpui::TestAppContext;
use serde_json::json;

use super::{Device, Running};
use crate::add_radio::Where;
use crate::station::{Dialog, Screen};

/// The page opens in its place on every device, each answer leads on or does its work, and the way back ends where
/// one came from. Nothing jumps to the settings.
#[gpui::test]
fn a_radio_is_added_on_a_page_of_the_screen(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = Running::start(cx, device);
        let is_phone = app.look(|s| s.phone.on);
        for screen in [Screen::Receive, Screen::Logbook, Screen::Stations] {
            app.look(|s| {
                s.show(screen);
                s.show_add_radio();
            });
            app.wait(0.1);
            app.look(|s| {
                assert!(s.adds_radio(), "{device:?}");
                assert_eq!(s.screen, screen, "{device:?}");
                assert_ne!(s.opened(), Some(Dialog::Settings), "{device:?}");
                assert_eq!(s.dialog, is_phone.then_some(Dialog::Radios), "{device:?}");
            });
            // Every card of the first question, and everything behind those that lead on, can be pressed and has a name.
            app.press(40, |s| {
                s.show(screen);
                s.show_add_radio();
            });
            for place in [Where::Usb, Where::Network, Where::Station, Where::Public] {
                app.look(|s| {
                    s.show(screen);
                    s.show_add_radio_at(place);
                });
                app.wait(0.1);
                let shown = app.state();
                assert_eq!(shown["add_radio"]["where"], place.word(), "{device:?}");
                // One step back is the first question, the next one the screen below.
                app.look(|s| s.leave_add_radio());
                app.look(|s| assert!(s.adds_radio() && s.screen == screen, "{device:?}"));
                app.look(|s| s.leave_add_radio());
                app.look(|s| {
                    assert!(!s.adds_radio() && s.screen == screen, "{device:?}");
                    assert_eq!(s.dialog, None, "{device:?}");
                });
            }
        }
        // Other programs open and close it too.
        app.call("show", json!({"screen": "Logbook", "add_radio": "open"}));
        app.call("show", json!({"add_radio": "network"}));
        assert_eq!(app.state()["add_radio"]["where"], "network");
        app.call("show", json!({"add_radio": "close"}));
        assert_eq!(app.state()["add_radio"]["open"], false);
        app.look(|s| assert_eq!(s.dialog, None, "{device:?}"));
        assert!(app.try_call("show", json!({"add_radio": "moon"})).is_err());
        // The sample signals need no second step.
        app.look(|s| {
            let all: Vec<usize> = s.radios.iter().map(|r| r.device).collect();
            all.into_iter().for_each(|d| s.disconnect(d));
            s.show(Screen::Logbook);
            s.show_add_radio_at(Where::Samples);
        });
        app.wait(0.2);
        app.look(|s| {
            assert!(!s.adds_radio() && s.screen == Screen::Receive, "{device:?}");
            assert!(s.radios.iter().any(|r| r.is_sample()), "{device:?}");
        });
    }
}

/// Without a radio the window of the radios has nothing to list, so it asks where one is at once.
#[gpui::test]
fn without_a_radio_the_question_comes_first(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = Running::start(cx, device);
        app.look(|s| {
            let all: Vec<usize> = s.radios.iter().map(|r| r.device).collect();
            all.into_iter().for_each(|d| s.disconnect(d));
            s.dialog = Some(Dialog::Radios);
        });
        app.wait(0.2);
        let is_phone = app.look(|s| s.phone.on);
        app.look(|s| {
            // A phone shows the question on the page of its radios.
            assert!(s.adds_radio() || is_phone, "{device:?}");
            assert_ne!(s.opened(), Some(Dialog::Settings), "{device:?}");
        });
        app.press(40, |s| s.dialog = Some(Dialog::Radios));
    }
}

/// The page in German and Turkish.
#[gpui::test]
fn the_page_speaks_other_languages(cx: &mut TestAppContext) {
    for language in ["Deutsch", "Türkçe"] {
        for device in [Device::Computer, Device::Iphone] {
            let mut app = Running::start(cx, device);
            app.call("set", json!({"values": {"Language": language}}));
            app.look(|_| crate::words::tests::missed());
            app.look(|s| s.show_add_radio());
            app.wait(0.2);
            for place in [Where::Usb, Where::Network, Where::Station] {
                app.look(|s| s.show_add_radio_at(place));
                app.wait(0.2);
            }
            app.look(|s| s.ask_radio_name("192.168.1.9:1234"));
            app.wait(0.2);
            // A word that is the same in every language is none that was missed.
            let words = |t: &String| {
                t.split(' ')
                    .filter(|w| w.len() > 3 && w.chars().all(|c| c.is_ascii_lowercase()))
                    .count()
            };
            let mut missed = app.look(|_| crate::words::tests::missed());
            missed.retain(|t| words(t) > 0);
            assert!(missed.is_empty(), "{language}, {device:?}: {missed:#?}");
        }
    }
}

/// The last step asks what the new radio is called. The name is shown wherever radios are listed, other programs
/// can set it too, and it is still there after a restart.
#[gpui::test]
fn a_new_radio_is_given_a_name(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let address = super::radio::radio();
        let mut app = Running::start(cx, device);
        app.look(|s| {
            s.show(Screen::Logbook);
            s.show_add_radio_at(Where::Network);
            s.take_listed_radio(&address);
        });
        for _ in 0..100 {
            if !app.state()["add_radio"]["naming"].is_null() {
                break;
            }
            app.wait(0.1);
        }
        assert_eq!(app.state()["add_radio"]["naming"], address, "{device:?}");
        app.look(|s| assert!(s.adds_radio() && s.named_radio().is_some(), "{device:?}"));
        app.listen();
        let heard = app.heard();
        for name in ["Name", "Done"] {
            assert!(heard.iter().any(|n| n.name == name), "{device:?}: {name}");
        }
        app.look(|s| {
            s.texts
                .insert(crate::which_radio::NAME, "  Attic   dish ".into());
            s.save_radio_name();
        });
        app.look(|s| {
            assert!(!s.adds_radio() && s.screen == Screen::Receive, "{device:?}");
            let radio = s.radios.iter().find(|r| !r.is_sample()).unwrap();
            assert_eq!(s.radio_title(radio), "Attic dish", "{device:?}");
            let kept = crate::config::round_trip(&s.config);
            assert_eq!(kept.called, s.config.called, "{device:?}");
        });
        // Other programs rename it, and an empty name brings the model back.
        app.call(
            "radio",
            json!({"action": "rename", "radio": address, "name": "Roof"}),
        );
        app.look(|s| assert_eq!(s.given_name(&address), Some("Roof"), "{device:?}"));
        app.call(
            "radio",
            json!({"action": "rename", "radio": address, "name": ""}),
        );
        app.look(|s| assert_eq!(s.given_name(&address), None, "{device:?}"));
        // The way back from the last step leads to the radio too, since it is connected.
        app.look(|s| {
            s.show_add_radio_at(Where::Network);
            s.ask_radio_name(&address);
            s.leave_add_radio();
            assert!(!s.adds_radio() && s.screen == Screen::Receive, "{device:?}");
        });
    }
}
