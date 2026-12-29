// SPDX-License-Identifier: MPL-2.0

//! The app without eyes and without a mouse.

use gpui::{KeyUpEvent, Keystroke, PlatformInput, TestAppContext};
use serde_json::json;

use super::{Device, Node, Running, SEARCH};
use crate::dialogs::PAGES;
use crate::screen::mhz;
use crate::station::{Screen, Slider};

impl Running {
    /// Presses a key and lets it go.
    pub fn tap(&mut self, key: &'static str) {
        self.cx.simulate_keystrokes(key);
        let keystroke = Keystroke::parse(key).unwrap();
        self.cx.update(|window, cx| {
            let up = PlatformInput::KeyUp(KeyUpEvent { keystroke });
            window.dispatch_event(up, cx);
        });
        self.wait(0.1);
    }

    fn focused(&mut self) -> Node {
        let mut nodes = self.heard();
        nodes.retain(|n| n.focused);
        assert_eq!(nodes.len(), 1, "{nodes:?}");
        nodes.remove(0)
    }

    /// Presses Tab until this has the focus.
    #[track_caller]
    pub(super) fn tab_to(&mut self, name: &str) -> Node {
        let mut seen = Vec::new();
        for _ in 0..400 {
            self.tap("tab");
            let node = self.focused();
            if node.name == name {
                return node;
            }
            seen.push(node.name);
        }
        panic!("{name} is not among {seen:?}");
    }
}

/// Goes everywhere with a screen reader. A button needs a text or `named`.
#[gpui::test]
fn everything_has_a_name(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = Running::start(cx, device);
        app.fill();
        app.call("set", json!({"values": {"Show info buttons": true}}));
        app.listen();
        let mut unnamed = std::collections::BTreeSet::new();
        for screen in Screen::ALL {
            app.call("show", json!({"screen": screen.label(), "window": "none"}));
            unnamed.extend(app.unnamed());
        }
        for page in PAGES {
            app.call("show", json!({"window": "settings", "page": page}));
            unnamed.extend(app.unnamed());
        }
        for window in [
            "radios",
            "recordings",
            "schedule",
            "layouts",
            "reports",
            "logbook tools",
            "macros",
        ] {
            app.call("show", json!({"window": window}));
            unnamed.extend(app.unnamed());
        }
        assert!(unnamed.is_empty(), "{device:?}: {unnamed:#?}");
    }
}

#[gpui::test]
fn the_keyboard_reaches_everything(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.listen();
    // The names of the screens are said, and Enter goes there.
    let logbook = app.tab_to("Logbook");
    assert_eq!(logbook.role, "Button");
    app.tap("enter");
    assert_eq!(app.look(|s| s.screen), Screen::Logbook);
    assert_eq!(app.focused().name, "Logbook");
    app.tap("shift-tab");
    assert_ne!(app.focused().name, "Logbook");

    // A slider moves with the arrow keys, and the radio stays where it is.
    app.call("show", json!({"screen": "Receive"}));
    let volume = app.tab_to("Volume");
    assert_eq!(volume.role, "Slider");
    let before = app.look(|s| (s.value(Slider::Volume), s.receivers[0].frequency));
    app.tap("left");
    let after = app.look(|s| (s.value(Slider::Volume), s.receivers[0].frequency));
    assert_eq!(after, (before.0 - 2.0, before.1));
    assert_eq!(app.focused().value, format!("{:.0} %", after.0));

    // Escape gives the keys back to the radio, and so does the mouse.
    app.tap("escape");
    assert_eq!(app.focused().name, "Perfect SDR");
    app.tap("up");
    assert!(app.look(|s| s.receivers[0].frequency) > before.1);
}

#[gpui::test]
fn typing_begins_where_the_keyboard_is(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.listen();
    app.call("show", json!({"window": "settings", "page": "Station"}));
    let field = app.tab_to("Grid locator");
    assert_eq!(field.role, "TextInput");
    let muted = app.look(|s| s.receivers[0].muted);
    for key in ["j", "o", "6", "2", "space", "m"] {
        app.tap(key);
    }
    assert_eq!(app.look(|s| s.text("Grid locator").to_string()), "JO62 M");
    assert_eq!(app.focused().value, "JO62 M");
    assert_eq!(app.look(|s| s.receivers[0].muted), muted);
    // Tab goes on, Shift and Tab come back.
    app.tap("tab");
    assert_ne!(app.focused().name, "Grid locator");
    app.tap("shift-tab");
    assert_eq!(app.focused().name, "Grid locator");
    app.tap("escape");
    assert_eq!(app.look(|s| s.editing), None);
}

#[gpui::test]
fn only_what_lies_on_top_can_be_reached(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.listen();
    app.call("set", json!({"values": {"Show info buttons": true}}));
    let button = app.tab_to("About Listen");
    app.tap("space");
    assert!(app.look(|s| s.hint.is_some()));
    let heard = app.heard();
    assert!(!heard.iter().any(|n| n.name == button.name), "{heard:?}");
    assert!(
        heard
            .iter()
            .any(|n| n.role == "Dialog" && n.name == "Listen")
    );
    // The keyboard is back where it was.
    app.tap("escape");
    assert_eq!(app.focused(), button);

    // The search says what is chosen.
    app.tap(SEARCH);
    for key in ["m", "u", "t", "e"] {
        app.tap(key);
    }
    let first = app.focused();
    assert_eq!(first.role, "ListBoxOption");
    app.tap("down");
    let second = app.focused();
    assert_eq!(second.role, "ListBoxOption");
    assert_ne!(first.name, second.name);
}

/// The frequency is one thing and not nine digits, and what is typed for it stays with it.
#[gpui::test]
fn the_frequency_is_said(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.listen();
    let dial = app.tab_to("Frequency of receiver 1");
    assert_eq!(dial.role, "SpinButton");
    let hz = app.look(|s| s.receivers[0].frequency);
    assert_eq!(dial.value, format!("{} MHz", mhz(hz)));
    app.tap("up");
    let hz = app.look(|s| s.receivers[0].frequency);
    assert_eq!(app.focused().value, format!("{} MHz", mhz(hz)));

    // Enter tunes there, and does not press what the keyboard is at.
    let screen = app.look(|s| s.screen);
    app.tab_to("Logbook");
    for key in ["1", "4", "5", ".", "5", "enter"] {
        app.tap(key);
    }
    assert_eq!(app.look(|s| s.receivers[0].frequency), 145.5e6);
    assert_eq!(app.look(|s| s.screen), screen);
    assert_eq!(app.focused().name, "Logbook");
}

/// Only the contacts in sight are there, and the arrow keys still reach all.
#[gpui::test]
fn the_arrows_go_through_a_long_list(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.listen();
    let contact = |i: usize| {
        let (day, hour, minute) = (1 + i / 20, i % 20, i % 60);
        let call = format!(
            "Q1A{}{}",
            (65 + i / 26) as u8 as char,
            (65 + i % 26) as u8 as char
        );
        format!(
            "<CALL:5>{call}<QSO_DATE:8>202601{day:02}<TIME_ON:4>{hour:02}{minute:02}<BAND:3>20m<MODE:2>CW<EOR>"
        )
    };
    let adif: String = (0..90).map(contact).collect();
    app.call("logbook", json!({"action": "import", "adif": adif}));
    app.call("show", json!({"screen": "Logbook"}));
    let is_contact = |node: &Node| node.name.contains("Q1A");
    let mut node = app.focused();
    for _ in 0..200 {
        if is_contact(&node) {
            break;
        }
        app.tap("tab");
        node = app.focused();
    }
    let first = node.name.clone();
    let mut names = std::collections::BTreeSet::new();
    for _ in 0..90 {
        let node = app.focused();
        assert!(is_contact(&node), "{node:?} after {}", names.len());
        names.insert(node.name);
        app.tap("down");
        app.wait(0.2);
    }
    assert_eq!(names.len(), 90);
    for _ in 0..90 {
        app.tap("up");
        app.wait(0.2);
    }
    assert_eq!(app.focused().name, first);
}

/// The names follow the language of the app.
#[gpui::test]
fn names_are_translated(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.call("set", json!({"values": {"Language": "Deutsch"}}));
    app.listen();
    assert_eq!(app.tab_to("Lautstärke").role, "Slider");
}
