// SPDX-License-Identifier: MPL-2.0

//! Choosing, copying and deleting in the fields, with keys and with the mouse.

use gpui::{
    Bounds, ClipboardItem, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, Point,
    TestAppContext, point, px,
};
use serde_json::json;

use super::{Device, Running, SEARCH};

const NAME: &str = "Grid locator";

/// The key with the one that commands have on this system.
fn command(key: &str) -> &'static str {
    match (cfg!(target_os = "macos"), key) {
        (true, "a") => "cmd-a",
        (true, "c") => "cmd-c",
        (true, "x") => "cmd-x",
        (true, _) => "cmd-v",
        (false, "a") => "ctrl-a",
        (false, "c") => "ctrl-c",
        (false, "x") => "ctrl-x",
        (false, _) => "ctrl-v",
    }
}

impl Running {
    fn text(&mut self, name: &str) -> String {
        self.look(|s| s.text(name).to_string())
    }

    fn copied(&mut self) -> Option<String> {
        self.cx.read_from_clipboard().and_then(|c| c.text())
    }

    fn chosen(&mut self, name: &str) -> String {
        self.look(|s| s.text(name)[s.chosen_text(name)].to_string())
    }

    /// Opens a field with this text in it, and tells where it is.
    fn write(&mut self, field: &'static str, text: &str) -> Bounds<Pixels> {
        self.look(|s| {
            s.texts.insert(field, text.into());
            s.edit(field);
        });
        self.wait(0.1);
        self.look(|s| s.typing.field_place()).unwrap()
    }

    fn click(&mut self, position: Point<Pixels>, count: usize) {
        for click_count in 1..=count {
            self.cx.simulate_event(MouseDownEvent {
                button: MouseButton::Left,
                position,
                click_count,
                ..Default::default()
            });
            self.wait(0.05);
            self.cx.simulate_event(MouseUpEvent {
                button: MouseButton::Left,
                position,
                click_count,
                ..Default::default()
            });
            self.wait(0.05);
        }
    }
}

#[gpui::test]
fn a_text_is_chosen_copied_and_deleted(cx: &mut TestAppContext) {
    for device in [Device::Computer, Device::Ipad, Device::Iphone] {
        let mut app = Running::start(cx, device);
        app.call("show", json!({"window": "settings", "page": "Station"}));
        app.write(NAME, "JO62QM");
        app.tap(command("a"));
        assert_eq!(app.chosen(NAME), "JO62QM", "{device:?}");
        app.tap(command("c"));
        assert_eq!(app.copied().as_deref(), Some("JO62QM"));
        // What is typed takes its place.
        app.tap("k");
        assert_eq!(app.text(NAME), "K");
        app.tap(command("v"));
        assert_eq!(app.text(NAME), "KJO62QM");
        // In the middle, in capitals like the rest.
        for key in ["home", "delete", "right", "x", "y"] {
            app.tap(key);
        }
        assert_eq!(app.text(NAME), "JXYO62QM");
        for key in ["shift-left", "shift-left", command("x")] {
            app.tap(key);
        }
        assert_eq!(app.text(NAME), "JO62QM");
        assert_eq!(app.copied().as_deref(), Some("XY"));
        app.tap(command("a"));
        app.tap("backspace");
        assert_eq!(app.text(NAME), "");
    }
}

#[gpui::test]
fn the_mouse_chooses_a_part(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.call("show", json!({"window": "settings", "page": "Station"}));
    let place = app.write(NAME, "ONE TWO THREE");
    let first = point(place.left() + px(18.0), place.center().y);
    app.click(first, 2);
    assert_eq!(app.chosen(NAME), "ONE");
    app.tap("backspace");
    assert_eq!(app.text(NAME), " TWO THREE");
    app.click(first, 3);
    assert_eq!(app.chosen(NAME), " TWO THREE");
    // Once puts the caret there, before the first letter if it is clicked beside it.
    app.click(point(place.left() + px(2.0), place.center().y), 1);
    app.tap("x");
    assert_eq!(app.text(NAME), "X TWO THREE");

    // Held and pulled to the end, and let go outside of the field.
    let end = point(place.right() + px(20.0), place.center().y);
    app.cx
        .simulate_mouse_down(first, MouseButton::Left, Modifiers::default());
    app.wait(0.05);
    app.cx
        .simulate_mouse_move(end, MouseButton::Left, Modifiers::default());
    app.wait(0.05);
    app.cx
        .simulate_mouse_up(end, MouseButton::Left, Modifiers::default());
    app.wait(0.05);
    let chosen = app.chosen(NAME);
    assert!(chosen.ends_with("THREE") && chosen.len() < 11, "{chosen}");
    app.tap("delete");
    assert!(!app.text(NAME).contains("THREE"));
    assert_eq!(app.look(|s| s.editing), Some(NAME));
}

#[gpui::test]
fn a_hidden_password_is_not_copied(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let secret = "QRZ password";
    assert!(app.look(|s| s.hides(secret)));
    app.cx
        .write_to_clipboard(ClipboardItem::new_string("before".into()));
    app.look(|s| {
        s.texts.insert(secret, "secret".into());
        s.edit(secret);
    });
    for key in ["a", "c", "x"] {
        app.tap(command(key));
    }
    assert_eq!(app.copied().as_deref(), Some("before"));
    assert_eq!(app.text(secret), "secret");
}

#[gpui::test]
fn the_search_has_the_same_keys(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.tap(SEARCH);
    for key in ["m", "u", "t", "home", "x", command("a"), command("c")] {
        app.tap(key);
    }
    assert_eq!(app.copied().as_deref(), Some("xmut"));
    app.tap("z");
    assert_eq!(app.look(|s| s.search.typed().to_string()), "z");
}

#[gpui::test]
fn a_frequency_is_copied_and_pasted(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.look(|s| s.tune(145.5125e6));
    app.wait(0.1);
    let shown = app.look(|s| s.receivers[0].frequency);
    app.tap(command("c"));
    let copied = app.copied().unwrap();
    assert!(
        (copied.parse::<f64>().unwrap() * 1e6 - shown).abs() < 1.0,
        "{copied}"
    );
    // The button does the same.
    app.cx
        .write_to_clipboard(ClipboardItem::new_string("145.525 MHz".into()));
    app.tap(command("v"));
    assert!((app.look(|s| s.receivers[0].frequency) - 145.525e6).abs() < 1.0);
    app.look(|s| s.copy_frequency());
    app.wait(0.1);
    assert_eq!(app.copied().as_deref(), Some("145.525"));
    // Something else does not move the receiver.
    app.cx
        .write_to_clipboard(ClipboardItem::new_string("Hello".into()));
    app.tap(command("v"));
    assert!((app.look(|s| s.receivers[0].frequency) - 145.525e6).abs() < 1.0);
}
