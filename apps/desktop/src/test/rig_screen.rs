// SPDX-License-Identifier: MPL-2.0

//! The page Radio of the transceiver screen, with the radio that the app makes up.

use gpui::{Bounds, Modifiers, MouseButton, Pixels, TestAppContext, point, px};
use serde_json::{Value, json};

use super::transceiver::{allow, until};
use super::{Device, Running};
use crate::station::Screen;
use crate::transceiver::face::{BUTTON, BUTTON_COMMAND};
use crate::transceiver::layout::{BANDS, BARS, Deed, Item};
use crate::words;

fn connected(cx: &mut TestAppContext, device: Device) -> Running {
    let mut app = Running::start(cx, device);
    app.call(
        "set",
        json!({"values": {"Transceiver connection": "Made-up radio", "Transceiver model": "Icom IC-7300"}}),
    );
    app.call("transceiver", json!({"action": "connect"}));
    until(&mut app, "connected", |s| s["connected"] == true);
    app.look(|s| s.open_transceiver());
    app.wait(0.2);
    app.listen();
    app
}

impl Running {
    /// Where something of the page was drawn last.
    #[track_caller]
    fn drawn(&mut self, key: &str) -> Bounds<Pixels> {
        self.wait(0.05);
        let found = self.look(|s| s.face.places.borrow().get(key).copied());
        found.unwrap_or_else(|| panic!("{key} was not drawn"))
    }

    /// Scrolls until it is in the window, as a person would.
    fn bring(&mut self, key: &str) -> Bounds<Pixels> {
        let size = self.device.size();
        for _ in 0..100 {
            let place = self.drawn(key);
            let steps = match () {
                _ if place.bottom() > size.height - px(100.0) => -1,
                _ if place.top() < px(130.0) => 1,
                _ => return place,
            };
            // At the edge, where the wheel does not turn a digit.
            let (x, y) = (f32::from(size.width) - 3.0, f32::from(size.height) / 2.0);
            // The same way on every system, although a notch is less on some.
            let steps = steps as f32 * 3.0 / crate::station::LINES_PER_NOTCH;
            self.call(
                "input",
                json!({"action": "scroll", "x": x, "y": y, "steps": steps}),
            );
        }
        panic!("{key} cannot be brought into the window")
    }

    fn click_part(&mut self, key: &str, part: f32) {
        let place = self.bring(key);
        let at = point(place.left() + place.size.width * part, place.center().y);
        self.cx.simulate_click(at, Modifiers::default());
        self.wait(0.05);
    }

    /// Pulls from one part of the width to another.
    fn pull(&mut self, key: &str, from: f32, to: f32) {
        let place = self.bring(key);
        let at = |part: f32| point(place.left() + place.size.width * part, place.center().y);
        self.cx
            .simulate_mouse_down(at(from), MouseButton::Left, Modifiers::default());
        for step in 1..=4 {
            let part = from + (to - from) * step as f32 / 4.0;
            self.cx
                .simulate_mouse_move(at(part), MouseButton::Left, Modifiers::default());
            self.wait(0.02);
        }
        self.cx
            .simulate_mouse_up(at(to), MouseButton::Left, Modifiers::default());
        self.wait(0.05);
    }

    pub fn names(&mut self) -> Vec<String> {
        self.wait(0.05);
        self.heard().into_iter().map(|n| n.name).collect()
    }
}

fn number(state: &Value, control: &str) -> f64 {
    let words = state["controls"][control]["value"].as_str().unwrap_or("");
    let first = words.split(' ').next().unwrap_or("");
    first.parse().unwrap_or(f64::NAN)
}

/// Everything that shows a radio is there on each device, and what is pulled and pressed reaches the radio.
#[gpui::test]
fn the_radio_is_turned_on_every_device(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut own = TestAppContext::single();
        let mut app = connected(&mut own, device);
        app.call("transceiver", json!({"frequency_hz": 14.1e6}));
        until(&mut app, "tuned", |s| s["frequency_hz"] == 14.1e6);
        app.wait(0.1);

        println!(
            "{device:?} {:?} {:?}",
            app.drawn("band 20 m"),
            device.size()
        );
        // A band line goes to that place of the band.
        app.click_part("band 20 m", 0.5);
        until(&mut app, "in the band", |s| {
            (s["frequency_hz"].as_f64().unwrap_or(0.0) - 14.175e6).abs() < 3e3
        });

        // The fine scale is pulled: to the left means higher.
        let before = app.look(|s| s.rig_value("a").unwrap());
        app.pull("fine 0", 0.8, 0.3);
        let after = app.look(|s| (s.rig_value("a").unwrap(), s.fine_width(0)));
        let moved = after.0 - before;
        assert!(
            (moved - after.1 / 2.0).abs() < after.1 / 20.0,
            "{device:?}: {moved} of {}",
            after.1
        );
        until(&mut app, "pulled", |s| s["frequency_hz"] == after.0);

        app.pull("slider af", 0.1, 0.75);
        until(&mut app, "louder", |s| (number(s, "af") - 75.0).abs() < 4.0);

        let names = app.names();
        for name in [
            "Transmit",
            "Allow transmitting",
            "Split",
            "Mode of the radio",
            "Volume",
            "Tuning bar 20 m",
        ] {
            assert!(
                names.iter().any(|n| n == name),
                "{device:?}: {name} in {names:#?}"
            );
        }
        own.quit();
    }
    let _ = cx;
}

#[gpui::test]
fn frequencies_are_typed_and_turned_by_digit(cx: &mut TestAppContext) {
    let mut app = connected(cx, Device::Computer);
    app.cx.simulate_keystrokes("7 . 0 7 4");
    app.wait(0.05);
    assert_eq!(app.look(|s| s.face.typed.clone()), "7.074");
    app.cx.simulate_keystrokes("enter");
    until(&mut app, "typed", |s| s["frequency_hz"] == 7.074e6);

    // One digit to the left is ten times as much.
    let digit = app.look(|s| s.face.digit);
    app.cx.simulate_keystrokes("up up down");
    let step = 10f64.powi(digit as i32);
    until(&mut app, "one up", |s| s["frequency_hz"] == 7.074e6 + step);
    app.cx.simulate_keystrokes("left up");
    until(&mut app, "ten up", |s| {
        s["frequency_hz"] == 7.074e6 + step + 10.0 * step
    });

    // With ALT the second frequency is tuned, and the main one stays.
    let main = 7.074e6 + 11.0 * step;
    app.look(|s| s.toggle_alt());
    app.cx.simulate_keystrokes("7 . 1 5 enter");
    until(&mut app, "second", |s| {
        s["controls"]["b"]["value"]
            .as_str()
            .unwrap_or("")
            .starts_with("7.150")
            && s["frequency_hz"] == main
    });
    app.look(|s| s.change_rig("split", 1.0));
    until(&mut app, "split", |s| {
        s["controls"]["split"]["value"] == "On"
    });
    app.look(|s| s.change_rig("swap", 1.0));
    until(&mut app, "swapped", |s| s["frequency_hz"] == 7.15e6);

    // Nonsense and what no radio can do changes nothing.
    app.look(|s| s.toggle_alt());
    app.cx.simulate_keystrokes("7 . . escape");
    app.wait(0.1);
    assert!(app.look(|s| s.face.typed.is_empty()));
    assert_eq!(app.call("transceiver", json!({}))["frequency_hz"], 7.15e6);
}

#[gpui::test]
fn meters_change_when_the_radio_sends(cx: &mut TestAppContext) {
    let mut app = connected(cx, Device::Computer);
    app.look(|s| s.send_rig_morse());
    assert_eq!(app.call("transceiver", json!({}))["transmitting"], false);
    app.look(|s| s.show(Screen::Rig));
    allow(&mut app);
    app.call("transceiver", json!({"action": "transmit"}));
    until(&mut app, "sends", |s| s["transmitting"] == true);
    app.wait(0.2);
    let names = app.names();
    assert!(names.iter().any(|n| n == "End transmitting"), "{names:#?}");
    until(&mut app, "measures", |s| number(s, "swr") >= 1.0);
    app.look(|s| s.stop_over());
    until(&mut app, "ends", |s| s["transmitting"] == false);
}

#[gpui::test]
fn the_page_is_arranged_and_kept(cx: &mut TestAppContext) {
    let mut app = connected(cx, Device::Computer);
    let first = app.call("transceiver", json!({"action": "get_layout"}));
    app.look(|s| {
        s.show_rig_part(BARS, false);
        s.show_rig_part(BANDS, false);
        s.change_layout(|l| l.move_group(0, true));
        // A button for a mode, and one for a command.
        s.begin_button(None);
        s.texts.insert(BUTTON, "Phone".into());
        assert!(s.finish_button().is_err(), "it does nothing yet");
        s.face.draft.as_mut().unwrap().deed = Some(Deed::Mode("LSB".into()));
        s.finish_button().unwrap();
        s.begin_button(None);
        s.texts.insert(BUTTON, "Raw".into());
        s.texts.insert(BUTTON_COMMAND, "14-01-00".into());
        s.face.draft.as_mut().unwrap().deed = Some(Deed::Command(String::new()));
        s.finish_button().unwrap();
        s.change_layout(|l| l.add_set("Contest")).unwrap();
        s.edit_layout(false);
    });
    app.wait(0.1);
    let names = app.names();
    assert!(
        !names.iter().any(|n| n.starts_with("Tuning bar ")),
        "{names:#?}"
    );
    assert!(names.iter().any(|n| n == "Phone"), "{names:#?}");
    let deed = app.look(|s| {
        let layout = s.rig_layout();
        let mut items = layout.groups.iter().flat_map(|g| &g.items);
        items.find_map(|i| match i {
            Item::Own(own) if own.text == "Phone" => Some(own.deed.clone()),
            _ => None,
        })
    });
    app.look(|s| s.run_own(&deed.unwrap()));
    until(&mut app, "the button works", |s| s["mode"] == "LSB");

    let path = app.home.join("layout.json");
    app.look(|s| s.save_layout_file(&path)).unwrap();
    let mine = app.call("transceiver", json!({"action": "get_layout"}));
    assert_ne!(mine, first);
    let reset = app.call("transceiver", json!({"action": "reset_layout"}));
    assert_eq!(reset, first);
    app.look(|s| s.load_layout_file(&path)).unwrap();
    assert_eq!(
        app.call("transceiver", json!({"action": "get_layout"})),
        mine
    );
    for wrong in ["", "[]", "{\"groups\": 5}", "{\"groups\": [{}]}"] {
        let wish = json!({"action": "set_layout", "layout": wrong});
        assert!(app.try_call("transceiver", wish).is_err(), "{wrong}");
    }
    assert_eq!(
        app.call("transceiver", json!({"action": "get_layout"})),
        mine
    );

    // Another model has its own.
    app.call("transceiver", json!({"action": "disconnect"}));
    app.call(
        "set",
        json!({"values": {"Transceiver model": "Kenwood TS-590S"}}),
    );
    app.call("transceiver", json!({"action": "connect"}));
    until(&mut app, "other radio", |s| s["connected"] == true);
    app.wait(0.1);
    app.look(|s| assert!(!s.rig_layout().is_hidden(BARS)));
}

/// Without a radio the page says so and helps.
#[gpui::test]
fn a_radio_can_be_made_up_with_one_press(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut own = TestAppContext::single();
        let mut app = Running::start(&mut own, device);
        app.look(|s| s.open_transceiver());
        app.listen();
        let names = app.names();
        let trial = names.iter().any(|n| n == "Try it with a made-up radio");
        assert!(trial, "{device:?}: {names:#?}");
        app.look(|s| s.try_made_up_radio());
        until(&mut app, "connected", |s| s["connected"] == true);
        // The strip above the waterfall leads back to the page.
        if !matches!(device, Device::Iphone | Device::IphoneOnItsSide) {
            app.look(|s| s.show(Screen::Receive));
            let names = app.names();
            let strip = names.iter().any(|n| n == "Transmit with the radio");
            assert!(strip, "{device:?}: {names:#?}");
        }
        own.quit();
    }
    let _ = cx;
}

/// The page can be pressed anywhere, as it is and while it is changed.
#[gpui::test]
fn everything_on_the_page_can_be_pressed(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut own = TestAppContext::single();
        let mut app = connected(&mut own, device);
        app.press(45, |s| s.open_transceiver());
        app.press(45, |s| {
            s.open_transceiver();
            if !s.face.editing {
                s.edit_layout(true);
            }
            if s.face.draft.is_none() {
                s.begin_button(None);
            }
        });
        own.quit();
    }
    let _ = cx;
}

#[gpui::test]
fn the_page_speaks_other_languages(cx: &mut TestAppContext) {
    for language in ["Deutsch", "T\u{fc}rk\u{e7}e"] {
        for device in [Device::Computer, Device::Iphone] {
            let mut own = TestAppContext::single();
            let mut app = connected(&mut own, device);
            app.call(
                "set",
                json!({"values": {"Language": language, "Show info buttons": true}}),
            );
            app.look(|_| words::tests::missed());
            app.wait(0.2);
            app.look(|s| {
                s.face.keys = true;
                s.unfolded.insert(BARS);
                s.show_rig_part(BARS, true);
            });
            app.wait(0.2);
            app.look(|s| s.show(Screen::Receive));
            app.wait(0.2);
            app.look(|s| s.open_transceiver());
            allow(&mut app);
            app.call("transceiver", json!({"action": "transmit"}));
            until(&mut app, "sends", |s| s["transmitting"] == true);
            app.wait(0.2);
            app.look(|s| {
                s.stop_over();
                s.edit_layout(true);
                s.begin_button(None);
                s.change_layout(|l| l.set = Some(0));
            });
            app.wait(0.2);
            app.look(|_| {
                for (_, help) in crate::transceiver::HELP {
                    words::t(*help);
                }
            });
            app.call("transceiver", json!({"action": "disconnect"}));
            app.wait(0.2);
            let small = |t: &String| {
                t.split(' ')
                    .filter(|w| w.len() > 3 && w.chars().all(|c| c.is_ascii_lowercase()))
                    .count()
            };
            let mut missed = app.look(|_| words::tests::missed());
            missed.retain(|t| small(t) > 0);
            assert!(missed.is_empty(), "{language}, {device:?}: {missed:#?}");
            own.quit();
        }
    }
    let _ = cx;
}

/// The settings in the menu of the radio are found, read and changed.
#[gpui::test]
fn the_menu_of_the_radio(cx: &mut TestAppContext) {
    use crate::transceiver::PAGE;
    use crate::transceiver::menu::{FIND, VALUE};
    let mut app = connected(cx, Device::Computer);
    let list = app.call("transceiver", json!({"action": "list_menu"}));
    let first = &list["menu"][0];
    assert_eq!(first["menu"], 1);
    assert_eq!(list["menu_can_be_read"], true);
    app.call(
        "transceiver",
        json!({"action": "write_menu", "menu": 2, "value": "07"}),
    );
    until(&mut app, "written", |s| s["menu_values"]["2"] == "07");
    for wrong in [
        json!({"action": "write_menu", "menu": 2}),
        json!({"action": "read_menu"}),
    ] {
        app.try_call("transceiver", wrong).unwrap_err();
    }

    app.look(|s| {
        s.set_option(PAGE, "Menu");
        s.texts.insert(FIND, "treble".into());
    });
    let shown = app.look(|s| s.menu_shown().iter().map(|i| i.number).collect::<Vec<_>>());
    assert!(!shown.is_empty() && shown.len() < 20, "{shown:?}");
    app.wait(0.1);
    app.look(|s| s.open_menu_setting(3));
    until(&mut app, "read", |s| s["menu_values"]["3"].is_string());
    app.look(|s| assert_eq!(s.text(VALUE), "0"));
    app.look(|s| {
        s.texts.insert(VALUE, "09".into());
        s.write_typed_menu();
    });
    until(&mut app, "changed", |s| s["menu_values"]["3"] == "09");
    // All of them, one after the other.
    app.look(|s| s.read_whole_menu());
    let count = list["menu"].as_array().unwrap().len();
    until(&mut app, "all read", |s| {
        s["menu_values"].as_object().unwrap().len() == count
    });
    app.look(|s| s.write_menu(1, " ").unwrap_err());
}

/// A radio with two receivers shows what both hear.
#[gpui::test]
fn two_spectra(cx: &mut TestAppContext) {
    use crate::transceiver::beside::{SPECTRA, SUB_SPECTRUM};
    let mut app = connected(cx, Device::Computer);
    app.call(
        "set",
        json!({"values": {"Transceiver model": "Icom IC-7610"}}),
    );
    until(&mut app, "the other one", |s| {
        s["status"].as_str().is_some_and(|n| n.contains("7610"))
    });
    for which in [1, 0] {
        app.look(|s| s.toggle(SPECTRA[which]));
        for _ in 0..400 {
            std::thread::sleep(std::time::Duration::from_millis(20));
            app.wait(0.05);
            if app.look(|s| s.spectrum_radio(which).is_some()) {
                break;
            }
        }
        assert!(app.look(|s| s.spectrum_radio(which).is_some()), "{which}");
    }
    app.look(|s| assert_ne!(s.spectrum_radio(0), s.spectrum_radio(1)));
    app.look(|s| s.toggle(SUB_SPECTRUM));
    app.wait(0.2);
    app.look(|s| {
        assert!(s.spectrum_radio(1).is_none());
        assert!(s.spectrum_radio(0).is_some());
    });
}

/// What the files of the radios say is there in every language, not only that of the radio in the other tests.
#[test]
fn every_radio_speaks_other_languages() {
    use perfect_sdr_rig::Kind;
    for (language, texts) in [
        (
            words::Language::German,
            include_str!("../../assets/words/de.txt"),
        ),
        (
            words::Language::Turkish,
            include_str!("../../assets/words/tr.txt"),
        ),
    ] {
        words::set_language(language);
        for radio in perfect_sdr_rig::definitions() {
            for control in radio.controls() {
                words::t(control.label.clone());
                if let Kind::Choice(all) = &control.kind {
                    all.iter().for_each(|c| _ = words::t(c.clone()));
                }
            }
        }
        let mut missed = words::tests::missed();
        let plain = |w: &str| w.len() > 3 && w.chars().skip(1).all(|c| c.is_ascii_lowercase());
        // Some words are the same in both.
        let same = |t: &String| texts.contains(&format!("\n\"{t}\" = "));
        missed.retain(|t| t.split(' ').any(plain) && !same(t));
        assert!(missed.is_empty(), "{language:?}: {missed:#?}");
    }
    words::set_language(words::Language::English);
}
