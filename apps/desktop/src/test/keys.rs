// SPDX-License-Identifier: MPL-2.0

//! Own keys, the mouse wheel, and made-up knobs and pads.

use gpui::{
    KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, ModifiersChangedEvent, MouseButton,
    PlatformInput, TestAppContext, point, px,
};
use perfect_sdr_knob::{Kind, Way};
use perfect_sdr_rig::Mode as Radio;
use serde_json::{Value, json};

use super::transceiver::{Told, allow, connected, has, until};
use super::{Device, Running};
use crate::keys::talk::TALK;
use crate::keys::wheel::{BY_MODE, COARSE, ROUND, STEPS};
use crate::keys::{FIND, KEYS, Named, page};
use crate::knobs;
use crate::station::{Mode, Slider, Station};
use crate::transceiver::send::ALLOWED;

const PAD: &str = "Made-up pad";
const SHUTTLE: &str = "Made-up shuttle";

impl Running {
    fn event(&mut self, event: PlatformInput) {
        self.cx.update(|window, cx| {
            window.dispatch_event(event, cx);
        });
        self.wait(0.05);
    }

    fn down(&mut self, key: &'static str) {
        let keystroke = Keystroke::parse(key).unwrap().with_simulated_ime();
        self.event(PlatformInput::KeyDown(KeyDownEvent {
            keystroke,
            is_held: false,
            prefer_character_input: false,
        }));
    }

    fn up(&mut self, key: &'static str) {
        let keystroke = Keystroke::parse(key).unwrap();
        self.event(PlatformInput::KeyUp(KeyUpEvent { keystroke }));
    }

    fn hit(&mut self, key: &'static str) {
        self.down(key);
        self.up(key);
    }

    fn key(&mut self, key: &str, function: &str) {
        let given = json!({"action": "set", "key": key, "function": function});
        self.call("keys", given);
    }

    fn frequency(&mut self) -> f64 {
        self.look(|s| s.receiver().unwrap().frequency)
    }

    fn at(&mut self, hz: f64) {
        self.look(|s| s.tune(hz));
        self.wait(0.05);
    }

    fn knob(&mut self, name: &str, kind: Kind) {
        self.look(|s| s.knobs.hand.as_mut().unwrap().plug(name, kind));
        self.wait(0.05);
    }

    fn says(&mut self, name: &str, bytes: &[u8]) {
        self.look(|s| s.knobs.hand.as_mut().unwrap().send(name, bytes));
        self.wait(0.05);
    }

    fn knobs(&mut self) {
        let on = json!({"values": {knobs::SWITCH: true}});
        self.call("set", on);
        self.wait(0.05);
    }

    /// Turns or presses something to learn it, and chooses what it does.
    fn teach(&mut self, function: &str, touched: impl FnOnce(&mut Self)) -> Value {
        self.call("knobs", json!({"action": "learn"}));
        touched(self);
        self.wait(2.5);
        let learned = self.call("knobs", json!({}))["learned"].clone();
        self.call("knobs", json!({"action": "set", "function": function}));
        learned
    }
}

fn keyed(app: &mut Running, told: &Told) {
    until(app, "keyed", |s| s["transmitting"] == true);
    told.lock().unwrap().clear();
}

#[track_caller]
fn let_go(app: &mut Running, told: &Told) {
    until(app, "let go", |s| {
        s["transmitting"] == false && s["sending"].is_null()
    });
    assert!(has(told, "RX"));
}

#[track_caller]
fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 0.5, "{a} is not {b}");
}

#[gpui::test]
fn a_key_does_what_was_chosen(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.at(100e6);
    app.key("f6", "Receiver 10 kHz up");
    app.key("shift-f6", "receiver 10 khz down");
    app.key("ctrl-alt-v", "Volume, less");
    app.hit("f6");
    app.hit("f6");
    app.hit("shift-f6");
    near(app.frequency(), 100.01e6);
    let volume = app.look(|s| s.value(Slider::Volume));
    app.hit("ctrl-alt-v");
    assert_eq!(app.look(|s| s.value(Slider::Volume)), volume - 5.0);

    // A function of the search, which is found while the window is drawn.
    let mute = |app: &mut Running| app.look(|s| s.receiver().unwrap().muted);
    let before = mute(&mut app);
    app.hit("m");
    app.wait(0.2);
    assert_ne!(mute(&mut app), before);
    app.key("f7", "Mute or unmute");
    app.hit("f7");
    app.wait(0.2);
    assert_eq!(mute(&mut app), before);

    // Nothing happens while somebody types, except together with Ctrl or Cmd.
    app.key("b", "Receiver 10 kHz up");
    app.key("ctrl-shift-b", "Receiver 10 kHz up");
    app.look(|s| {
        s.open_settings(page::PAGE);
        s.texts.insert(FIND, String::new());
    });
    app.wait(0.2);
    app.look(|s| s.edit(FIND));
    app.wait(0.2);
    app.cx.simulate_input("bbm");
    app.wait(0.1);
    assert_eq!(app.look(|s| s.text(FIND).to_string()), "bbm");
    near(app.frequency(), 100.01e6);
    app.hit("ctrl-shift-b");
    near(app.frequency(), 100.02e6);
}

#[gpui::test]
fn a_combination_is_recorded(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.at(100e6);
    let wanted = || Named::new("Receiver 1 MHz up", "");
    let keys = |app: &mut Running| app.look(|s| s.own_keys());
    let usual = keys(&mut app);
    app.look(|s| s.record_key(wanted(), None));
    // The system needs this one, and says so.
    app.down(match cfg!(target_os = "macos") {
        true => "cmd-c",
        false => "ctrl-c",
    });
    assert!(app.look(|s| s.keys.refused.is_some() && s.records_key()));
    app.hit("ctrl-shift-u");
    assert!(!app.look(|s| s.records_key() || s.keys.refused.is_some()));
    // It was only recorded, not done.
    near(app.frequency(), 100e6);
    app.hit("ctrl-shift-u");
    near(app.frequency(), 101e6);

    // One that is taken: the person decides.
    app.look(|s| s.record_key(wanted(), None));
    app.hit("m");
    assert!(app.look(|s| s.keys.conflict.is_some()));
    assert_eq!(keys(&mut app).len(), usual.len() + 1);
    app.look(Station::take_key);
    let own = keys(&mut app);
    assert!(own.iter().any(|o| o.key == "m" && o.does == wanted()));
    assert!(!own.iter().any(|o| o.does.name == "Mute or unmute"));

    // Escape ends it without a change.
    app.look(|s| s.record_key(wanted(), None));
    app.hit("escape");
    assert!(!app.look(|s| s.records_key()));
    assert_eq!(keys(&mut app), own);

    // Another key instead of the one it had.
    app.look(|s| s.record_key(wanted(), Some("m".into())));
    app.hit("f9");
    let own = keys(&mut app);
    assert!(!own.iter().any(|o| o.key == "m"));
    assert!(own.iter().any(|o| o.key == "f9"));

    app.look(Station::usual_keys);
    assert_eq!(keys(&mut app), usual);
    assert_eq!(app.look(|s| s.text(KEYS).to_string()), "");
}

#[gpui::test]
fn programs_and_files_change_keys_too(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let file = app.home.join("keys.json");
    app.key("alt-f6", "Receiver step up");
    for wrong in [
        json!({"action": "set", "key": "m", "function": "Live"}),
        json!({"action": "set", "key": "secondary-k", "function": "Live"}),
        json!({"action": "set", "key": "f5", "function": "Make coffee"}),
        json!({"action": "set", "key": "", "function": "Live"}),
        json!({"action": "remove", "key": "f12"}),
        json!({"action": "import", "text": "nothing"}),
        json!({"action": "sing"}),
    ] {
        assert!(app.try_call("keys", wrong.clone()).is_err(), "{wrong}");
    }
    let given = json!({"action": "set", "key": "m", "function": "Live", "replace": true});
    let own = app.call("keys", given)["keys"].clone();
    app.look(|s| s.write_saved(crate::picked::Saved::Keys, &file).unwrap());
    let text = app.call("keys", json!({"action": "export"}))["text"].clone();
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        text.as_str().unwrap()
    );
    let usual = app.call("keys", json!({"action": "usual"}));
    assert_eq!(usual["usual"], true);
    assert_ne!(usual["keys"], own);
    app.look(|s| s.read_picked(crate::picked::Picked::Keys, &file));
    let loaded = app.call("keys", json!({}));
    assert_eq!(loaded["keys"], own);
    let left = app.call("keys", json!({"action": "remove", "key": "alt-f6"}));
    assert_eq!(
        left["keys"].as_array().unwrap().len() + 1,
        own.as_array().unwrap().len()
    );
    app.call("keys", json!({"action": "import", "text": text}));

    // They are there after a restart.
    app.look(|s| s.save());
    let mut app = app.start_again(cx);
    assert_eq!(app.call("keys", json!({}))["keys"], own);
}

#[gpui::test]
fn keys_control_the_transceiver(cx: &mut TestAppContext) {
    let (mut app, told) = connected(cx);
    app.call(
        "transceiver",
        json!({"action": "save_macro", "macro": "Low power", "command": "PC005;"}),
    );
    app.key("f6", "Transceiver 1 kHz up");
    app.key("f7", "Transceiver macro: Low power");
    app.key("f8", "Transceiver value: Volume, more");
    // Three presses, faster than the radio can tell where it is.
    for _ in 0..3 {
        app.hit("f6");
    }
    until(&mut app, "tuned", |s| s["frequency_hz"] == 7.103e6);
    app.hit("f7");
    until(&mut app, "macro", |_| has(&told, "PC005"));
    let gain = |s: &Value| {
        let all = s["controls"].as_object().unwrap();
        let gain = all.values().find(|c| c["label"] == "Volume");
        gain.map(|c| c["value"].to_string())
    };
    let before = gain(&app.call("transceiver", json!({})));
    assert!(before.is_some());
    app.hit("f8");
    until(&mut app, "louder", |s| gain(s) != before);

    // A mode of the radio is a function like any other.
    let found = app.call("search", json!({"text": "transceiver mode"}));
    let all = found["functions"].as_array().unwrap();
    let name = all.iter().filter_map(|f| f["name"].as_str());
    let name = name.map(String::from).find(|n| n.contains("USB"));
    app.key("f9", &name.expect("a mode"));
    app.hit("f9");
    until(&mut app, "mode", |s| {
        s["mode"].as_str().is_some_and(|m| m.starts_with("USB"))
    });
    let like = app.look(|s| s.transceiver.status.mode.as_ref().and_then(|m| m.like));
    assert_eq!(like, Some(Radio::Usb));
}

#[gpui::test]
fn talking_ends_with_the_key(cx: &mut TestAppContext) {
    let (mut app, told) = connected(cx);
    app.key("f6", TALK);
    app.key("ctrl-shift-t", TALK);
    // Only if the person has allowed it.
    app.hit("f6");
    app.wait(0.5);
    assert!(!app.look(|s| s.talks() || s.is_over()));
    assert!(!told.lock().unwrap().iter().any(|t| t.starts_with("TX")));
    allow(&mut app);

    app.down("f6");
    keyed(&mut app, &told);
    // The system repeats a key that is held.
    app.event(PlatformInput::KeyDown(KeyDownEvent {
        keystroke: Keystroke::parse("f6").unwrap(),
        is_held: true,
        prefer_character_input: false,
    }));
    app.up("a");
    assert!(app.look(|s| s.talks()));
    app.up("f6");
    let_go(&mut app, &told);

    // The other keys of a combination count too.
    app.down("ctrl-shift-t");
    keyed(&mut app, &told);
    app.event(PlatformInput::ModifiersChanged(ModifiersChangedEvent {
        modifiers: Modifiers {
            control: true,
            ..Default::default()
        },
        capslock: Default::default(),
    }));
    let_go(&mut app, &told);
    app.up("t");

    // Nobody tells about the key when another window is in front.
    app.cx.update(|window, _| window.activate_window());
    app.down("f6");
    keyed(&mut app, &told);
    app.cx.deactivate_window();
    let_go(&mut app, &told);
    assert!(!app.look(|s| s.talks()));
    app.cx.update(|window, _| window.activate_window());
    app.up("f6");

    // Switched off in the middle.
    app.down("f6");
    keyed(&mut app, &told);
    app.look(|s| s.toggle(ALLOWED));
    let_go(&mut app, &told);
    app.wait(0.5);
    assert!(!app.look(|s| s.is_over()));
    app.up("f6");
}

#[gpui::test]
fn talking_ends_after_the_longest_time(cx: &mut TestAppContext) {
    let (mut app, told) = connected(cx);
    app.key("f6", TALK);
    allow(&mut app);
    // In minutes.
    app.look(|s| s.options.insert(crate::transmit::LONGEST, "0.02"));
    app.down("f6");
    keyed(&mut app, &told);
    // The key stays down.
    let_go(&mut app, &told);
    app.wait(1.0);
    assert!(!app.look(|s| s.is_over() || s.talks()));
    app.up("f6");
}

#[gpui::test]
fn the_wheel_turns_farther_and_round(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let turn = |app: &mut Running, modifiers: Modifiers, y: f32| {
        app.at(100e6);
        let position = point(px(700.0), px(y));
        app.event(PlatformInput::Scroll(gpui::ScrollEvent {
            position,
            delta: gpui::ScrollDelta::Lines(point(0.0, crate::station::LINES_PER_NOTCH)),
            modifiers,
            ..Default::default()
        }));
        app.wait(0.3);
        app.frequency() - 100e6
    };
    app.look(|s| s.step = 1e3);
    let none = Modifiers::default();
    let shift = Modifiers {
        shift: true,
        ..none
    };
    let control = Modifiers {
        control: true,
        ..none
    };
    // The spectrum is above the waterfall, where Shift goes back in time.
    let spectrum = (60..500).step_by(20).map(|y| y as f32);
    let found: Vec<f32> = spectrum
        .filter(|y| turn(&mut app, none, *y) >= 1e3)
        .collect();
    let y = found[1];
    let scroll = |app: &mut Running, modifiers| turn(app, modifiers, y);
    let plain = scroll(&mut app, none);
    near(scroll(&mut app, shift), plain * 2.0);
    if !cfg!(target_os = "macos") {
        near(scroll(&mut app, control), plain * 5.0);
    }
    app.look(|s| s.toggle(ROUND));
    near(scroll(&mut app, none), -plain);
    app.look(|s| s.toggle(ROUND));

    app.look(|s| {
        s.toggle(BY_MODE);
        s.receiver_mut().unwrap().mode = Mode::Usb;
    });
    near(scroll(&mut app, none), plain / 10.0);
    app.look(|s| s.toggle(COARSE));
    near(scroll(&mut app, none), plain);
    app.call("set", json!({"values": {STEPS[3].0: "500 Hz"}}));
    near(scroll(&mut app, none), plain / 2.0);
    app.look(|s| s.receiver_mut().unwrap().mode = Mode::Cw);
    near(app.look(|s| s.tuning_step()), 100.0);
    // One step for everything again.
    app.call("set", json!({"values": {"Step, kHz": 2.5}}));
    assert!(!app.look(|s| s.is_on(BY_MODE)));
    near(app.look(|s| s.tuning_step()), 2500.0);
}

#[gpui::test]
fn a_digit_is_held_and_left_with_the_arrows(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.at(100e6);
    app.look(|s| s.press_receiver_digit(s.selected(), 1e3));
    app.wait(0.3);
    near(app.frequency(), 100.001e6);
    app.wait(0.5);
    let held = app.frequency();
    assert!(held >= 100.003e6, "{held}");
    app.look(|s| s.let_digit_go());
    app.wait(0.5);
    near(app.frequency(), held);

    let click = |s: &mut Station| {
        s.press_receiver_digit(s.selected(), 1e3);
        s.let_digit_go();
    };
    app.at(99.999e6);
    app.look(click);
    app.hit("left");
    app.hit("up");
    near(app.frequency(), 100.01e6);
    app.hit("right");
    app.hit("right");
    app.hit("down");
    near(app.frequency(), 100.0099e6);
    // Later they do again what they always did.
    app.wait(11.0);
    assert_eq!(app.look(|s| s.chosen_digit()), None);
    app.look(click);
    let corner = point(px(3.0), px(3.0));
    app.cx
        .simulate_mouse_down(corner, MouseButton::Left, Modifiers::default());
    app.cx
        .simulate_mouse_up(corner, MouseButton::Left, Modifiers::default());
    app.wait(0.1);
    assert_eq!(app.look(|s| s.chosen_digit()), None);
}

#[gpui::test]
fn a_shuttle_tunes_at_once(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    assert!(app.call("knobs", json!({}))["devices"] == json!([]));
    assert!(app.try_call("knobs", json!({"action": "learn"})).is_err());
    app.knobs();
    app.knob(SHUTTLE, Kind::ShuttleXpress);
    app.look(|s| s.step = 1e3);
    app.at(100e6);
    // The first report only tells where the wheel stands.
    app.says(SHUTTLE, &[0, 10, 0, 0, 0]);
    app.says(SHUTTLE, &[0, 13, 0, 0, 0]);
    near(app.frequency(), 100.003e6);
    app.says(SHUTTLE, &[0, 12, 0, 0, 0]);
    near(app.frequency(), 100.002e6);
    let state = app.call("knobs", json!({}));
    assert_eq!(state["devices"][0]["name"], SHUTTLE);
    let last = state["devices"][0]["last"].as_str().unwrap();
    assert!(last.starts_with("Dial"), "{last}");

    // The ring goes on as long as it is held.
    app.at(100e6);
    app.says(SHUTTLE, &[3, 12, 0, 0, 0]);
    app.wait(2.0);
    let held = app.frequency();
    assert!(held > 100.004e6, "{held}");
    app.says(SHUTTLE, &[0, 12, 0, 0, 0]);
    let held = app.frequency();
    app.wait(1.0);
    near(app.frequency(), held);

    // Unplugged while the ring is held, and then there again.
    app.says(SHUTTLE, &[7, 12, 0, 0, 0]);
    app.look(|s| s.knobs.hand.as_mut().unwrap().unplug(SHUTTLE));
    app.wait(0.1);
    let held = app.frequency();
    app.wait(1.0);
    near(app.frequency(), held);
    assert_eq!(app.call("knobs", json!({}))["devices"], json!([]));
    app.knob(SHUTTLE, Kind::ShuttleXpress);
    app.at(100e6);
    app.says(SHUTTLE, &[0, 1, 0, 0, 0]);
    app.says(SHUTTLE, &[0, 2, 0, 0, 0]);
    near(app.frequency(), 100.001e6);
}

#[gpui::test]
fn a_controller_is_learned(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.knobs();
    app.knob(PAD, Kind::Midi);
    // An encoder around 64, a slider and a key.
    let learned = app.teach("Receiver 100 Hz", |app| {
        for value in [65, 65, 66, 63, 63] {
            app.says(PAD, &[0xb0, 16, value]);
        }
    });
    assert_eq!(learned["way"], Way::Offset.name(), "{learned}");
    assert_eq!(learned["turns"], true);
    let learned = app.teach("Volume", |app| {
        for value in [60, 61, 62, 63, 62, 61] {
            app.says(PAD, &[0xb0, 7, value]);
        }
    });
    assert_eq!(learned["way"], Way::Place.name(), "{learned}");
    let learned = app.teach("Receiver 1 MHz up", |app| {
        app.says(PAD, &[0x90, 60, 100]);
        app.says(PAD, &[0x80, 60, 0]);
    });
    assert_eq!(learned["turns"], false);

    app.at(100e6);
    app.says(PAD, &[0xb0, 16, 67]);
    app.says(PAD, &[0xb0, 16, 63]);
    near(app.frequency(), 100.0002e6);
    app.says(PAD, &[0xb0, 7, 127]);
    assert_eq!(app.look(|s| s.value(Slider::Volume)), 100.0);
    app.says(PAD, &[0xb0, 7, 0]);
    assert_eq!(app.look(|s| s.value(Slider::Volume)), 0.0);
    app.says(PAD, &[0x90, 60, 100]);
    app.says(PAD, &[0x90, 60, 0]);
    near(app.frequency(), 101.0002e6);

    // Turned round, by a program.
    let all = app.call("knobs", json!({}))["controls"].clone();
    assert_eq!(all.as_array().unwrap().len(), 3, "{all}");
    let control = all[0]["control"].clone();
    app.call(
        "knobs",
        json!({"action": "set", "device": PAD, "control": control, "function": "Receiver 100 Hz", "reversed": true}),
    );
    app.says(PAD, &[0xb0, 16, 65]);
    near(app.frequency(), 101.0001e6);

    // Nobody switches transmitting on from outside.
    for name in [ALLOWED, crate::transmit::ON_AIR] {
        let wish = json!({"action": "set", "device": PAD, "control": "Note 1", "function": name});
        assert!(app.try_call("knobs", wish).is_err(), "{name}");
    }
    let given = json!({"action": "remove", "device": PAD, "control": all[2]["control"]});
    let left = app.call("knobs", given);
    assert_eq!(left["controls"].as_array().unwrap().len(), 2);

    // After a restart it is the same, and the switch stays on.
    app.look(|s| s.save());
    let mut app = app.start_again(cx);
    app.wait(0.1);
    let again = app.call("knobs", json!({}));
    assert_eq!(again["on"], true);
    assert_eq!(again["controls"], left["controls"]);
    app.look(|s| s.connect_samples());
    app.wait(0.1);
    app.knob(PAD, Kind::Midi);
    app.says(PAD, &[0xb0, 7, 127]);
    assert_eq!(app.look(|s| s.value(Slider::Volume)), 100.0);
}

#[gpui::test]
fn a_button_talks_as_long_as_it_is_down(cx: &mut TestAppContext) {
    let (mut app, told) = connected(cx);
    app.knobs();
    app.knob(PAD, Kind::Midi);
    app.teach(TALK, |app| app.says(PAD, &[0x90, 60, 100]));
    app.says(PAD, &[0x90, 60, 100]);
    app.says(PAD, &[0x80, 60, 0]);
    assert!(!app.look(|s| s.is_over()));
    allow(&mut app);
    app.says(PAD, &[0x90, 60, 100]);
    keyed(&mut app, &told);
    app.says(PAD, &[0x80, 60, 0]);
    let_go(&mut app, &told);
    // The cable is pulled out in the middle.
    app.says(PAD, &[0x90, 60, 100]);
    keyed(&mut app, &told);
    app.look(|s| s.knobs.hand.as_mut().unwrap().unplug(PAD));
    let_go(&mut app, &told);
    app.knob(PAD, Kind::Midi);

    // And when they are switched off altogether.
    app.says(PAD, &[0x90, 60, 100]);
    keyed(&mut app, &told);
    app.call("set", json!({"values": {knobs::SWITCH: false}}));
    let_go(&mut app, &told);
}

/// The two pages with everything they can show, pressed anywhere.
#[gpui::test]
fn the_pages_can_be_pressed(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.knobs();
    app.knob(PAD, Kind::Midi);
    app.teach("Volume", |app| app.says(PAD, &[0xb0, 7, 60]));
    app.press(45, |s| s.open_settings(knobs::PAGE));
    app.press(45, |s| {
        s.open_settings(page::PAGE);
        s.texts.insert(FIND, "mute".into());
    });
}
