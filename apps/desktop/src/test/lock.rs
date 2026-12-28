// SPDX-License-Identifier: MPL-2.0

//! The lock of the program in the whole app.

use std::time::Duration;

use gpui::TestAppContext;
use serde_json::json;

use super::transceiver::{self, has};
use super::{Device, Running};
use crate::lock::{AGAIN, IDLE, NEW, OLD, PAGE, PROGRAMS, UNLOCK, way_back};
use crate::station::Screen;
use crate::transceiver::send::ALLOWED;

const PASSWORD: &str = "quiet forest";
const KEYS: &str = match cfg!(target_os = "macos") {
    true => "cmd-shift-l",
    false => "ctrl-shift-l",
};

/// Types into the settings.
fn choose(app: &mut Running, old: &str, new: &str, again: &str) -> String {
    app.look(|s| {
        for (field, text) in [(OLD, old), (NEW, new), (AGAIN, again)] {
            s.texts.insert(field, text.into());
        }
        s.notice = None;
        s.save_lock_password();
        s.notice.take().map_or(String::new(), |n| n.0)
    })
}

fn with_password(cx: &mut TestAppContext, device: Device) -> Running {
    let mut app = Running::start(cx, device);
    choose(&mut app, "", PASSWORD, PASSWORD);
    assert!(app.look(|s| s.lock.has_password()));
    app
}

fn is_locked(app: &mut Running) -> bool {
    app.look(|s| s.lock.is_on())
}

fn type_password(app: &mut Running, text: &str) {
    app.cx.simulate_input(text);
    app.cx.simulate_keystrokes("enter");
    app.wait(0.1);
}

#[gpui::test]
fn the_lock_is_opened_with_the_password_only(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = with_password(cx, device);
        app.listen();
        app.call("show", json!({"screen": "Logbook"}));
        app.look(|s| s.toggle(PROGRAMS));
        app.cx.simulate_keystrokes(KEYS);
        app.wait(0.1);
        assert!(is_locked(&mut app), "{device:?}");
        let heard = app.heard();
        let says = |text: &str| {
            heard
                .iter()
                .any(|n| n.name.contains(text) || n.value.contains(text))
        };
        assert!(says("The program is locked"), "{heard:#?}");
        // Nothing of what is behind it can be seen or pressed.
        assert!(!says("Waterfall") && !says("Settings"), "{heard:#?}");
        app.press(37, |_| ());
        app.cx.simulate_keystrokes(super::SEARCH);
        app.cx.simulate_keystrokes("escape");
        app.wait(0.1);
        assert!(is_locked(&mut app) && !app.look(|s| s.search.is_open()));
        assert_eq!(app.look(|s| s.screen), Screen::Logbook);

        type_password(&mut app, "wrong");
        assert!(is_locked(&mut app));
        type_password(&mut app, PASSWORD);
        assert!(!is_locked(&mut app), "{device:?}");
        assert_eq!(app.look(|s| s.text(UNLOCK).to_string()), "");
        // It is the window from before.
        app.wait(0.1);
        assert!(app.heard().len() > heard.len());
    }
}

#[gpui::test]
fn a_password_is_chosen_and_changed(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    // Without one it shows where to choose it.
    app.cx.simulate_keystrokes(KEYS);
    app.wait(0.1);
    assert!(!is_locked(&mut app));
    assert_eq!(app.look(|s| s.page), PAGE);
    let error = app.try_call("lock", json!({"action": "lock"})).unwrap_err();
    assert!(error.contains("password"), "{error}");

    assert!(choose(&mut app, "", "abc", "abc").contains("At least 4"));
    assert!(choose(&mut app, "", "abcd", "abce").contains("not the same"));
    assert!(choose(&mut app, "", "", "").contains("twice"));
    assert_eq!(
        choose(&mut app, "", PASSWORD, PASSWORD),
        "The password is set"
    );
    assert!(choose(&mut app, "no", "other", "other").contains("wrong"));
    assert_eq!(
        choose(&mut app, PASSWORD, "other", "other"),
        "The password is set"
    );
    assert!(choose(&mut app, "other", "", "").contains("no password any more"));
    assert!(!app.look(|s| s.lock.has_password()));

    // It stands nowhere, neither in the files nor in what programs are told.
    choose(&mut app, "", PASSWORD, PASSWORD);
    app.look(|s| s.unsaved = true);
    app.wait(3.0);
    let folder = crate::config::folder().unwrap();
    for file in std::fs::read_dir(folder).unwrap().flatten() {
        let text = std::fs::read(file.path()).unwrap_or_default();
        let text = String::from_utf8_lossy(&text);
        assert!(!text.contains(PASSWORD), "{:?}", file.path());
    }
    app.look(|s| s.texts.insert(NEW, PASSWORD.into()));
    let state = app.state().to_string();
    assert!(!state.contains(PASSWORD));
}

#[gpui::test]
fn other_programs_wait_until_it_is_open(cx: &mut TestAppContext) {
    let mut app = with_password(cx, Device::Computer);
    let allowed = app.try_call("set", json!({"values": {PROGRAMS: true}}));
    assert!(allowed.is_err() || !app.look(|s| s.is_on(PROGRAMS)));
    let state = app.call("lock", json!({"action": "lock"}));
    assert_eq!(state["locked"], true);
    for (tool, given) in [
        ("state", json!({})),
        ("receiver", json!({"frequency_hz": 7e6})),
        ("lock", json!({})),
    ] {
        let error = app.try_call(tool, given).unwrap_err();
        assert!(error.contains("locked"), "{error}");
    }
    // Once the person allowed them they go on, but they do not open it.
    app.look(|s| s.toggle(PROGRAMS));
    app.call("receiver", json!({"frequency_hz": 7e6}));
    assert!(
        app.try_call("set", json!({"values": {UNLOCK: PASSWORD}}))
            .is_err()
    );
    let _ = app.try_call("input", json!({"action": "type", "text": PASSWORD}));
    let _ = app.try_call("input", json!({"action": "key", "text": "enter"}));
    assert_eq!(app.call("lock", json!({}))["locked"], true);
}

#[gpui::test]
fn it_locks_without_use_and_stays_locked(cx: &mut TestAppContext) {
    let mut app = with_password(cx, Device::Computer);
    app.look(|s| s.lock.unused_for(Duration::from_secs(400)));
    app.wait(1.5);
    assert!(!is_locked(&mut app), "it is off");
    app.look(|s| s.set_option(IDLE, "5 min"));
    app.look(|s| s.lock.unused_for(Duration::from_secs(200)));
    app.wait(1.5);
    assert!(!is_locked(&mut app));
    app.look(|s| s.lock.unused_for(Duration::from_secs(301)));
    app.wait(1.5);
    assert!(is_locked(&mut app));

    let mut app = app.start_again(cx);
    app.wait(0.2);
    assert!(is_locked(&mut app), "closing it opened the lock");
    type_password(&mut app, PASSWORD);
    assert!(!is_locked(&mut app));
}

#[gpui::test]
fn many_wrong_passwords_take_time(cx: &mut TestAppContext) {
    let mut app = with_password(cx, Device::Computer);
    app.look(|s| s.lock_program());
    app.wait(0.1);
    for _ in 0..3 {
        type_password(&mut app, "wrong");
    }
    // Now not even the right one helps for some seconds.
    type_password(&mut app, PASSWORD);
    assert!(is_locked(&mut app));
}

#[gpui::test]
fn a_file_opens_it_for_who_forgot(cx: &mut TestAppContext) {
    let mut app = with_password(cx, Device::Computer);
    let path = way_back().unwrap();
    assert!(path.starts_with(&app.home), "{path:?}");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    // One that lies there from before does not count.
    std::fs::write(&path, "").unwrap();
    app.look(|s| s.lock_program());
    app.wait(2.5);
    assert!(is_locked(&mut app) && !path.exists());
    std::fs::write(&path, "").unwrap();
    app.wait(2.5);
    assert!(!is_locked(&mut app) && !path.exists());
    assert!(!app.look(|s| s.lock.has_password()));
}

#[gpui::test]
fn nothing_is_sent_while_it_is_locked(cx: &mut TestAppContext) {
    let (mut app, told) = transceiver::connected(cx);
    choose(&mut app, "", PASSWORD, PASSWORD);
    transceiver::allow(&mut app);
    app.call("transceiver", json!({"action": "transmit"}));
    transceiver::until(&mut app, "keyed", |s| s["transmitting"] == true);
    app.look(|s| s.lock_program());
    assert!(!app.look(|s| s.is_on(ALLOWED)));
    for _ in 0..400 {
        std::thread::sleep(Duration::from_millis(20));
        app.wait(0.05);
        if has(&told, "RX") {
            break;
        }
    }
    assert!(has(&told, "RX"), "it still transmits");
    type_password(&mut app, PASSWORD);
    assert!(!is_locked(&mut app) && !app.look(|s| s.is_on(ALLOWED)));
}
