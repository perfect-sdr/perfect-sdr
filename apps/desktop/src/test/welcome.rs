// SPDX-License-Identifier: MPL-2.0

//! The setup at the first start, and the modules that are in the menu.

use gpui::TestAppContext;
use serde_json::{Value, json};

use super::{Device, Running};
use crate::modules::{GROUPS, MODULES, PAGE};
use crate::station::{Screen, Station};
use crate::tablet::beside;
use crate::welcome::Step;
use crate::words;

fn type_text(app: &mut Running, text: &str) {
    app.call("input", json!({"action": "type", "text": text}));
}

fn press(app: &mut Running, key: &str) {
    app.call("input", json!({"action": "key", "text": key}));
}

fn in_menu(app: &mut Running) -> Vec<String> {
    let state = app.call("setup", json!({}));
    let modules = state["modules"].as_array().unwrap().iter();
    let there = modules.filter(|m| m["in_menu"] == true);
    there
        .map(|m| m["name"].as_str().unwrap().to_string())
        .collect()
}

/// Like somebody who has never seen the app, with nothing but the keyboard.
#[gpui::test]
fn a_new_user_is_led_through(cx: &mut TestAppContext) {
    let mut app = Running::start_new(cx, Device::Computer);
    assert_eq!(app.look(|s| s.welcome.step()), Some(Step::Hello));
    press(&mut app, "enter");
    // The first field waits for the callsign.
    type_text(&mut app, "ta1abc");
    assert_eq!(app.look(|s| s.text("Callsign").to_string()), "TA1ABC");
    let words = app.look(|s| s.callsign_words()).unwrap();
    assert!(words.contains("zone 20"), "{words}");
    press(&mut app, "tab");
    type_text(&mut app, "Deniz");
    press(&mut app, "enter");
    type_text(&mut app, "kn41");
    press(&mut app, "enter");
    assert_eq!(app.look(|s| s.welcome.step()), Some(Step::Modules));
    app.look(|s| s.pick_group(3));
    press(&mut app, "enter");
    assert_eq!(app.look(|s| s.welcome.step()), Some(Step::Radio));
    press(&mut app, "escape");
    press(&mut app, "enter");
    press(&mut app, "enter");
    assert_eq!(app.look(|s| s.welcome.step()), None);
    let kept = crate::config::load();
    assert!(kept.welcomed);
    let set = |name: &str| kept.set.get(name).map(String::as_str);
    assert_eq!(set("Callsign"), Some("TA1ABC"));
    assert_eq!(set("Operator name"), Some("Deniz"));
    assert_eq!(set("Grid locator"), Some("KN41"));
    assert_eq!(set("Logbook module"), Some("false"));
    assert_eq!(set("Scan module"), None);
    // The next start is the usual one, without what was left out.
    let mut app = app.start_again(cx);
    assert_eq!(app.look(|s| s.welcome.step()), None);
    assert_eq!(
        in_menu(&mut app),
        [
            "Scan",
            "SSTV",
            "FT8",
            "Digital",
            "Propagation",
            "Recordings",
            "Stations"
        ]
    );
}

#[gpui::test]
fn whoever_skips_it_gets_everything(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = Running::start_new(cx, device);
        assert!(app.look(|s| s.welcome.is_open()), "{device:?}");
        app.look(|s| s.end_welcome());
        app.wait(0.1);
        assert_eq!(in_menu(&mut app).len(), MODULES.len());
        let mut app = app.start_again(cx);
        assert!(!app.look(|s| s.welcome.is_open()), "{device:?}");
    }
}

/// Somebody who had the app before it had a welcome.
#[gpui::test]
fn who_knows_the_app_is_not_asked(cx: &mut TestAppContext) {
    let app = Running::start_new(cx, Device::Computer);
    let path = crate::config::folder().unwrap().join("desktop.conf");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "device = 1-2\nset.Callsign = TA0ABC\n").unwrap();
    let mut app = app.start_again(cx);
    assert!(!app.look(|s| s.welcome.is_open()));
    assert_eq!(app.look(|s| s.text("Callsign").to_string()), "TA0ABC");
    assert_eq!(in_menu(&mut app).len(), MODULES.len());
}

#[gpui::test]
fn every_page_of_the_setup_can_be_pressed(cx: &mut TestAppContext) {
    for device in Device::ALL {
        for step in Step::ALL {
            let mut app = Running::start(cx, device);
            app.press(41, |s| {
                s.dialog = None;
                s.open_welcome();
                while s.welcome.step() != Some(step) {
                    s.next_step();
                }
            });
        }
    }
}

#[gpui::test]
fn groups_and_modules_decide_what_is_in_the_menu(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let state = app.call("setup", json!({"groups": "satellites, Just listen"}));
    assert_eq!(state["groups"].as_array().unwrap().len(), GROUPS.len());
    let there = in_menu(&mut app);
    assert!(!there.contains(&"DX spots".to_string()) && !there.contains(&"QSL cards".to_string()));
    assert_eq!(there.len(), MODULES.len() - 6, "{there:?}");
    // The parts beside the waterfall go with their modules.
    app.call("setup", json!({"groups": "Just listen"}));
    assert!(app.look(|s| !s.is_on(beside::LOG) && !s.is_on(beside::SEND)));
    app.call("set", json!({"values": {"Logbook module": true}}));
    assert!(app.look(|s| s.is_on(beside::LOG) && !s.is_on(beside::SEND)));
    // What was left out can still be opened.
    app.call("show", json!({"screen": "Satellites"}));
    assert_eq!(app.look(|s| s.screen), Screen::Satellites);
    let wrong = app.try_call("setup", json!({"groups": "Gardening"}));
    assert!(wrong.unwrap_err().contains("Just listen"));
    assert!(app.try_call("setup", json!({"action": "sing"})).is_err());
    app.call("setup", json!({"groups": "Everything"}));
    assert_eq!(in_menu(&mut app).len(), MODULES.len());
}

/// Every screen and menu without any module, on every device.
#[gpui::test]
fn the_app_works_without_any_module(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = Running::start(cx, device);
        for module in MODULES {
            app.call("set", json!({"values": {module.switch: false}}));
        }
        app.call("show", json!({"window": "settings", "page": PAGE}));
        for screen in Screen::ALL {
            app.call("show", json!({"screen": screen.label(), "window": "none"}));
        }
        app.call("show", json!({"screen": "Receive"}));
        app.press(61, |_| ());
    }
}

#[gpui::test]
fn other_programs_can_lead_through_it(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Ipad);
    let page = |app: &mut Running, action: &str| {
        app.call("setup", json!({"action": action}))["page"].clone()
    };
    assert_eq!(page(&mut app, "open"), "Welcome");
    assert_eq!(page(&mut app, "next"), "Your station");
    assert_eq!(page(&mut app, "next"), "Modules");
    assert_eq!(page(&mut app, "back"), "Your station");
    assert_eq!(page(&mut app, "close"), Value::Null);
    // Opening anything else ends it as well.
    page(&mut app, "open");
    app.call("show", json!({"screen": "Logbook"}));
    assert_eq!(page(&mut app, "state"), Value::Null);
}

/// Somebody who cannot read the language of the app finds their own, at the first start and later.
#[gpui::test]
fn the_language_is_chosen_at_the_start_and_in_the_settings(cx: &mut TestAppContext) {
    let shows = |app: &mut Running, text: &str| {
        let all = app.heard();
        all.iter().any(|n| n.name == text || n.value == text)
    };
    for device in Device::ALL {
        let mut app = Running::start_new(cx, device);
        app.listen();
        let names: Vec<_> = app.heard().into_iter().map(|n| n.name).collect();
        for name in ["English", "Deutsch", "Türkçe"] {
            assert!(names.iter().any(|n| n == name), "{device:?} {names:?}");
        }
        if device == Device::Computer {
            app.tab_to("Türkçe");
            app.tap("enter");
        } else {
            app.look(|s| s.set_option(words::CHOICE, "Türkçe"));
        }
        app.wait(0.2);
        assert!(app.look(|s| s.welcome.is_open()));
        assert!(shows(&mut app, &words::t("Your station starts here")));
        assert_ne!(
            words::t("Your station starts here"),
            "Your station starts here"
        );
        app.look(|s| s.end_welcome());
        let mut app = app.start_again(cx);
        app.listen();
        assert_eq!(words::language(), words::Language::Turkish);
        app.look(|s| s.open_settings(words::CHOICE));
        app.wait(0.2);
        // English and German are not called İngilizce and Almanca.
        for name in ["English", "Deutsch", "Türkçe"] {
            assert!(shows(&mut app, name), "{device:?} {name}");
        }
        assert_eq!(
            Station::page_label(words::CHOICE),
            words::raw("Dil (Language)")
        );
    }
}
