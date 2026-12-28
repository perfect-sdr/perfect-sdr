// SPDX-License-Identifier: MPL-2.0

//! Goes to every place of the app on every device and presses everything. What counts is that nothing breaks.

use gpui::TestAppContext;
use serde_json::json;

use super::{Device, Running};
use crate::dialogs::PAGES;
use crate::station::Screen;
use crate::words::{self, tests};

#[gpui::test]
fn draws_every_screen_and_page(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = Running::start(cx, device);
        app.call(
            "set",
            json!({"values": {"Show info buttons": true, "Grid locator": "KN41"}}),
        );
        for screen in Screen::ALL {
            app.call("show", json!({"screen": screen.label()}));
            // Beside the waterfall it is a part of the Listen screen.
            let shown = match device {
                Device::Computer | Device::Ipad if screen == Screen::Transmit => Screen::Receive,
                _ => screen,
            };
            assert_eq!(app.look(|s| s.screen), shown, "{device:?}");
        }
        for view in crate::propagation::VIEWS {
            app.look(|s| s.show_air(view));
            app.wait(0.1);
        }
        for page in PAGES {
            app.call("show", json!({"window": "settings", "page": page}));
        }
        for window in [
            "radios",
            "recordings",
            "schedule",
            "layouts",
            "reports",
            "logbook tools",
            "macros",
            "none",
        ] {
            app.call("show", json!({"window": window}));
        }
    }
}

/// Goes through the app in German and Turkish. What a new page says needs a line in both files of assets/words.
#[gpui::test]
fn speaks_other_languages(cx: &mut TestAppContext) {
    // Names, and what is the same in every language.
    const SAME: &[&str] = &["DX cluster", "flrig", "MT63-"];
    for (language, word) in [("Deutsch", "Wasserfall"), ("Türkçe", "Şelale")] {
        for device in Device::ALL {
            let mut app = Running::start(cx, device);
            app.fill();
            let values =
                json!({"Language": language, "Show info buttons": true, "Grid locator": "KN41"});
            app.call("set", json!({"values": values}));
            app.listen();
            tests::missed();
            for screen in Screen::ALL {
                app.call("show", json!({"screen": screen.label(), "window": "none"}));
            }
            for view in crate::propagation::VIEWS {
                app.look(|s| s.show_air(view));
                app.wait(0.1);
            }
            app.look(|s| s.open_map_sheet());
            app.look(|s| s.pick_place(Some((50.0, 8.0))));
            app.call("show", json!({"screen": "Propagation"}));
            app.look(crate::station::Station::show_radio_screen);
            app.wait(0.1);
            app.look(crate::station::Station::close_radio_screen);
            for page in PAGES {
                app.call("show", json!({"window": "settings", "page": page}));
            }
            for way in crate::remote_page::WAYS {
                app.call("set", json!({"values": {crate::remote_page::WAY: way}}));
                app.call(
                    "show",
                    json!({"window": "settings", "page": crate::remote::PAGE}),
                );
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
            }
            assert_eq!(app.look(|_| words::t("Waterfall")), word);
            let words = |t: &String| {
                t.split(' ')
                    .filter(|w| w.len() > 3 && w.chars().all(|c| c.is_ascii_lowercase()))
                    .count()
            };
            let mut missed = app.look(|_| tests::missed());
            missed.retain(|t| words(t) > 0 && !SAME.iter().any(|s| t.starts_with(s)));
            assert!(missed.is_empty(), "{language}, {device:?}: {missed:#?}");
            // Other programs always speak English with the app.
            let state = app.state();
            assert_eq!(state["screen"], app.look(|s| s.screen.label()), "{state}");
            // The search knows the words of both languages, and answers in English too.
            for text in [word, "waterfall"] {
                let found = app.call("search", json!({"text": text}));
                let names = found["functions"].as_array().unwrap().iter();
                let is = |name: &str| name.to_lowercase().contains("waterfall");
                assert!(
                    names.clone().any(|f| is(f["name"].as_str().unwrap())),
                    "{text}: {found}"
                );
            }
        }
    }
}

/// Everything that Ctrl+K finds.
fn run_every_function(cx: &mut TestAppContext, device: Device) {
    let mut app = Running::start(cx, device);
    app.call("set", json!({"values": {"Grid locator": "KN41"}}));
    let list = app.call("search", json!({}));
    let names: Vec<String> = list["functions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["name"].as_str().unwrap().to_string())
        .collect();
    assert!(names.len() > 200, "{}", names.len());
    // One of more than a hundred transceivers is like the other.
    let model = |name: &&String| name.starts_with(crate::transceiver::setup::MODEL);
    let models = names.iter().filter(model).skip(3).cloned();
    let models: Vec<String> = models.collect();
    let mut choices = std::collections::HashMap::new();
    for name in names.into_iter().filter(|n| !models.contains(n)) {
        // There are thousands of choices by now. All of them once are enough, elsewhere the first ones of each.
        if let Some((option, _)) = name.split_once(": ") {
            let count = choices.entry(option.to_string()).or_insert(0);
            *count += 1;
            if device != Device::Computer && *count > 2 {
                continue;
            }
        }
        // Some say why they cannot be done now, which is fine.
        let _ = app.try_call("search", json!({"run": name}));
    }
}

#[gpui::test]
fn runs_every_function_on_a_computer(cx: &mut TestAppContext) {
    run_every_function(cx, Device::Computer);
}

#[gpui::test]
fn runs_every_function_on_an_ipad(cx: &mut TestAppContext) {
    run_every_function(cx, Device::Ipad);
}

#[gpui::test]
fn runs_every_function_on_an_iphone(cx: &mut TestAppContext) {
    run_every_function(cx, Device::Iphone);
}

/// Presses every screen, and goes on wherever that leads.
fn press_everything(cx: &mut TestAppContext, device: Device) {
    let mut app = Running::start(cx, device);
    app.fill();
    for screen in Screen::ALL {
        app.call("show", json!({"screen": screen.label(), "window": "none"}));
        app.press(37, |_| ());
    }
}

#[gpui::test]
fn a_child_presses_everything_on_a_computer(cx: &mut TestAppContext) {
    press_everything(cx, Device::Computer);
}

#[gpui::test]
fn a_child_presses_everything_on_an_ipad(cx: &mut TestAppContext) {
    press_everything(cx, Device::Ipad);
}

#[gpui::test]
fn a_child_presses_everything_on_an_upright_ipad(cx: &mut TestAppContext) {
    press_everything(cx, Device::IpadUpright);
}

#[gpui::test]
fn a_child_presses_everything_on_an_iphone(cx: &mut TestAppContext) {
    press_everything(cx, Device::Iphone);
}

#[gpui::test]
fn a_child_presses_everything_on_an_iphone_on_its_side(cx: &mut TestAppContext) {
    press_everything(cx, Device::IphoneOnItsSide);
}

#[gpui::test]
fn draws_every_theme(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let themes = app.call("themes", json!({}));
    assert_eq!(themes["problems"], json!([]));
    let themes = themes["themes"].as_array().unwrap().clone();
    assert!(themes.len() > 3);
    for theme in themes {
        app.call("set", json!({"values": {"Theme": theme["name"]}}));
        for screen in Screen::ALL {
            app.call("show", json!({"screen": screen.label()}));
        }
    }
}
