// SPDX-License-Identifier: MPL-2.0

//! Macros for the transceiver, with the radio the app makes up.

use std::path::PathBuf;

use gpui::TestAppContext;
use serde_json::{Value, json};

use super::transceiver::{allow, until};
use super::{Device, Running};
use crate::station::Screen;
use crate::transceiver::macros::{LINE, MACROS, NAME};
use crate::transceiver::{PAGE, SWITCH};

fn connect(app: &mut Running, model: &str) {
    app.call(
        "set",
        json!({"values": {"Transceiver connection": "Made-up radio", "Transceiver model": model}}),
    );
    app.call("transceiver", json!({"action": "connect"}));
    until(app, "connected", |s| s["connected"] == true);
}

fn connected(cx: &mut TestAppContext) -> Running {
    let mut app = Running::start(cx, Device::Computer);
    connect(&mut app, "Icom IC-7300");
    app
}

fn save(app: &mut Running, name: &str, steps: &str) {
    app.call(
        "transceiver",
        json!({"action": "save_macro", "macro": name, "steps": steps}),
    );
}

/// Runs a macro to its end and returns what is said then.
#[track_caller]
fn run(app: &mut Running, name: &str) -> String {
    app.call("transceiver", json!({"action": "run_macro", "macro": name}));
    ended(app)
}

#[track_caller]
fn ended(app: &mut Running) -> String {
    let list = json!({"action": "list_macros"});
    for _ in 0..1000 {
        std::thread::sleep(std::time::Duration::from_millis(10));
        app.wait(0.05);
        let state = app.call("transceiver", list.clone());
        if state["running"] == false {
            return state["state"].as_str().unwrap_or_default().into();
        }
    }
    panic!("{:#}", app.call("transceiver", list));
}

fn value(app: &mut Running, name: &str) -> Value {
    app.call("transceiver", json!({}))["controls"][name]["value"].clone()
}

#[gpui::test]
fn a_macro_goes_through_its_steps(cx: &mut TestAppContext) {
    let mut app = connected(cx);
    save(&mut app, "Quiet", "af 10\nnb on");
    save(
        &mut app,
        "Evening",
        "# For the net\nfrequency 7.100 MHz\nmode LSB\n@ 100\nfrequency +5 kHz\nmacro quiet\nagc Fast\n06-00",
    );
    assert_eq!(run(&mut app, "evening"), "Evening: done");
    let state = app.call("transceiver", json!({}));
    assert_eq!(
        (&state["frequency_hz"], &state["mode"]),
        (&json!(7.105e6), &json!("LSB"))
    );
    assert_eq!(state["last_command"], "06-00: 06-00");
    assert_eq!(value(&mut app, "nb"), "On");
    assert_eq!(value(&mut app, "af"), "10 %");
    assert_eq!(value(&mut app, "agc"), "Fast");
    save(&mut app, "Turn", "nb toggle");
    run(&mut app, "Turn");
    assert_eq!(value(&mut app, "nb"), "Off");

    // The search finds them.
    let found = app.call("search", json!({"text": "Evening"}));
    assert!(
        found["functions"]
            .to_string()
            .contains("Transceiver macro: Evening"),
        "{found}"
    );
}

#[gpui::test]
fn a_macro_stops_at_the_first_refusal(cx: &mut TestAppContext) {
    let mut app = connected(cx);
    save(&mut app, "Wrong", "af 10\n\naf 500\naf 20");
    let said = run(&mut app, "Wrong");
    assert_eq!(said, "Wrong, line 3: Volume cannot be 500");
    assert_eq!(value(&mut app, "af"), "10 %");
    save(&mut app, "Tried", "try af 500\ntry coffee_x\naf 20");
    assert_eq!(
        run(&mut app, "Tried"),
        "Tried: done, except 2 lines. The first is 1: Volume cannot be 500"
    );
    assert_eq!(value(&mut app, "af"), "20 %");
    // No command for this radio.
    save(&mut app, "Bytes", "ZZ\naf 30");
    assert!(run(&mut app, "Bytes").starts_with("Bytes, line 1: "));
    assert_eq!(value(&mut app, "af"), "20 %");

    // It says so in the inner macro too.
    save(&mut app, "Outer", "macro Wrong");
    assert_eq!(
        run(&mut app, "Outer"),
        "Outer, line 3 of Wrong: Volume cannot be 500"
    );

    for (name, steps) in [
        ("A", "macro B"),
        ("B", "macro A"),
        ("Lost", "macro Nothing"),
        ("Empty", "# only this"),
    ] {
        save(&mut app, name, steps);
    }
    for (name, reason) in [
        ("A", "without end"),
        ("Lost", "There is no macro"),
        ("Empty", "no steps"),
    ] {
        let wish = json!({"action": "run_macro", "macro": name});
        let error = app.try_call("transceiver", wish).unwrap_err();
        assert!(error.contains(reason), "{error}");
    }
    for wrong in [
        json!({"action": "save_macro", "macro": "X", "steps": "af 10\npowr 50"}),
        json!({"action": "save_macro", "macro": "", "steps": "af 10"}),
        json!({"action": "save_macro", "macro": "X"}),
        json!({"action": "save_macro", "macro": "X", "steps": " "}),
        json!({"action": "save_macro", "macro": "X", "steps": "af 10", "for_radio": "Kettle"}),
        json!({"action": "delete_macro", "macro": "X"}),
        json!({"action": "snapshot", "value": "Everything"}),
        json!({"action": "import_macros"}),
    ] {
        assert!(
            app.try_call("transceiver", wrong.clone()).is_err(),
            "{wrong}"
        );
    }
}

#[gpui::test]
fn a_macro_can_be_stopped_and_does_not_block(cx: &mut TestAppContext) {
    let mut app = connected(cx);
    save(&mut app, "Long", "af 10\npause 10 min\naf 20");
    let begin = json!({"action": "run_macro", "macro": "Long"});
    app.call("transceiver", begin.clone());
    app.until("pausing", |_| true);
    until(&mut app, "first step", |s| {
        s["controls"]["af"]["value"] == "10 %"
    });
    assert!(
        app.try_call("transceiver", begin)
            .unwrap_err()
            .contains("still running")
    );
    // Everything else goes on.
    app.call("transceiver", json!({"frequency_hz": 21.2e6}));
    until(&mut app, "tuned", |s| s["frequency_hz"] == 21.2e6);
    for _ in 0..200 {
        if app.look(|s| s.macro_state().unwrap().0.contains("step 2 of 3")) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
        app.wait(0.05);
    }
    app.call("transceiver", json!({"action": "stop_macro"}));
    assert_eq!(ended(&mut app), "Long, line 2: stopped");
    assert_eq!(value(&mut app, "af"), "10 %");

    // And it ends with the connection.
    app.call(
        "transceiver",
        json!({"action": "run_macro", "macro": "Long"}),
    );
    app.look(|s| s.toggle(SWITCH));
    app.wait(0.2);
    assert!(app.look(|s| s.macro_state().is_none()));
    assert!(app.look(|s| s.run_macro("Long")).is_err());
}

#[gpui::test]
fn a_macro_sends_only_when_allowed(cx: &mut TestAppContext) {
    let mut app = connected(cx);
    let all = [
        ("Key", "transmit on\n@ 200\ntransmit off\naf 10"),
        ("Bytes", "1C-00-01\naf 10"),
        ("Tune", "press tune\naf 10"),
        ("Words", "morse TEST\naf 10"),
    ];
    for (name, steps) in all {
        save(&mut app, name, steps);
        let said = run(&mut app, name);
        assert!(said.starts_with(&format!("{name}, line 1: ")), "{said}");
        assert_eq!(app.call("transceiver", json!({}))["transmitting"], false);
    }
    allow(&mut app);
    app.call(
        "transceiver",
        json!({"action": "run_macro", "macro": "Key"}),
    );
    until(&mut app, "keyed", |s| s["transmitting"] == true);
    assert_eq!(ended(&mut app), "Key: done");
    until(&mut app, "let go", |s| s["transmitting"] == false);
    assert_eq!(run(&mut app, "Words"), "Words: done");
    // What ends too early lets the radio go.
    save(&mut app, "Held", "transmit on\naf 500");
    assert!(run(&mut app, "Held").starts_with("Held, line 2"));
    until(&mut app, "let go again", |s| s["transmitting"] == false);
}

#[gpui::test]
fn a_snapshot_brings_the_radio_back(cx: &mut TestAppContext) {
    let mut app = connected(cx);
    save(
        &mut app,
        "Before",
        "frequency 14.074 MHz\nmode USB-D\nagc Slow\nnb on\naf 30\npower 20\nSecond frequency 14.100 MHz",
    );
    run(&mut app, "Before");
    let kept = app.call("transceiver", json!({"action": "snapshot"}));
    let kept = kept["kept"].clone();
    let steps: Vec<&str> = kept["steps"].as_str().unwrap().lines().collect();
    assert_eq!(
        (&kept["group"], &kept["radio"]),
        (&json!("Snapshots"), &json!("Icom IC-7300"))
    );
    let place = |start: &str| {
        let found = steps.iter().position(|s| s.starts_with(start));
        found.unwrap_or_else(|| panic!("{start}: {steps:#?}"))
    };
    assert!(place("frequency 14.074000 MHz") < place("mode USB-D"));
    assert!(place("mode USB-D") < place("try filter"));
    assert!(place("try filter") < place("try af 30"));
    for sends in ["vox", "tune", "break_in", "transmit"] {
        assert!(
            !steps
                .iter()
                .any(|s| s.starts_with(&format!("try {sends} "))),
            "{sends}: {steps:#?}"
        );
    }
    save(
        &mut app,
        "After",
        "frequency 3.7 MHz\nmode LSB\nagc Fast\nnb off\naf 80\npower 90\nSecond frequency 3.8 MHz",
    );
    run(&mut app, "After");
    let said = run(&mut app, kept["name"].as_str().unwrap());
    let list = app.call("transceiver", json!({"action": "list_macros"}));
    assert!(said.ends_with(": done"), "{said}: {list:#}");
    let state = app.call("transceiver", json!({}));
    assert_eq!(
        (&state["frequency_hz"], &state["mode"]),
        (&json!(14.074e6), &json!("USB-D"))
    );
    let now = &state["controls"];
    let all = ["agc", "nb", "af", "power", "b"].map(|n| now[n]["value"].as_str().unwrap());
    assert_eq!(all, ["Slow", "On", "30 %", "20 %", "14.1000 MHz"]);

    let some = json!({"action": "snapshot", "macro": "Place", "value": "frequency, mode"});
    let some = app.call("transceiver", some);
    assert!(
        !some["kept"]["steps"].as_str().unwrap().contains("af"),
        "{some}"
    );
    // What is left out on the screen stays left out.
    app.look(|s| {
        for kind in ["Frequency", "Mode", "Filter", "Values for sending"] {
            s.toggle_in_snapshot(kind);
        }
        let name = s.take_snapshot(None, None).unwrap();
        let steps = s
            .macros()
            .into_iter()
            .find(|m| m.name == name)
            .unwrap()
            .steps;
        assert!(
            steps.contains("af 30") && !steps.contains("\nmode ") && !steps.contains("power"),
            "{steps}"
        );
        s.toggle_in_snapshot("Mode");
        assert!(s.is_in_snapshot("Mode") && !s.is_in_snapshot("Filter"));
    });
}

#[gpui::test]
fn macros_belong_to_a_radio(cx: &mut TestAppContext) {
    let mut app = connected(cx);
    // As an older version of the app has kept them.
    app.look(|s| s.texts.insert(MACROS, r#"[["Old","06 01"]]"#.into()));
    assert_eq!(run(&mut app, "old"), "Old: done");
    let mine =
        json!({"action": "save_macro", "macro": "Mine", "steps": "af 40", "for_radio": "this"});
    app.call("transceiver", mine);
    let other = |steps: &str| {
        json!({"action": "save_macro", "macro": "Mine", "steps": steps, "for_radio": "Kenwood TS-590S",
            "group": "Home", "description": "Not here"})
    };
    app.call("transceiver", other("af 50"));
    app.call("transceiver", other("af 60"));
    let theirs = json!({"action": "save_macro", "macro": "Theirs", "steps": "MD2", "for_radio": "Kenwood TS-590S"});
    app.call("transceiver", theirs);
    let all = app.call("transceiver", json!({"action": "list_macros"}));
    assert_eq!(all["macros"].as_array().unwrap().len(), 4, "{all:#}");
    run(&mut app, "Mine");
    assert_eq!(value(&mut app, "af"), "40 %");
    let wrong = app.try_call(
        "transceiver",
        json!({"action": "run_macro", "macro": "Theirs"}),
    );
    assert!(wrong.unwrap_err().contains("Kenwood TS-590S"));
    app.look(|s| assert_eq!(s.macros_here().len(), 2));
    app.call("transceiver", json!({"action": "disconnect"}));
    connect(&mut app, "Kenwood TS-590S");
    assert_eq!(run(&mut app, "Theirs"), "Theirs: done");
    run(&mut app, "Mine");
    assert_eq!(value(&mut app, "af"), "60 %");
}

#[gpui::test]
fn macros_go_into_a_file_and_back(cx: &mut TestAppContext) {
    let mut app = connected(cx);
    save(&mut app, "One", "af 10\n# remark");
    save(&mut app, "Two", "mode CW");
    let path: PathBuf = app.home.join("macros.json");
    let said = app.look(|s| s.export_macro_file(&path)).unwrap();
    assert!(said.starts_with("2 macros saved"), "{said}");
    let before = app.look(|s| s.macros());
    app.call(
        "transceiver",
        json!({"action": "delete_macro", "macro": "One"}),
    );
    save(&mut app, "Two", "mode USB");
    let read = json!({"action": "import_macros", "file": path});
    let done = app.call("transceiver", read.clone());
    assert_eq!(done["report"]["taken"], 2, "{done}");
    app.look(|s| {
        let names: Vec<_> = s.macros().into_iter().map(|m| m.name).collect();
        assert_eq!(names, ["Two", "One", "Two 2"]);
        assert_eq!(s.macros()[1], before[0]);
        s.undo_macros();
        assert_eq!(s.macros().len(), 1);
    });
    app.call("transceiver", read.clone());
    let again = app.call("transceiver", read);
    // The second Two has another name now, so it comes once more.
    assert_eq!(again["report"]["were_there"], 1, "{again}");
    for (name, text) in [
        ("x.json", "{}"),
        ("x.txt", ""),
        ("x.txt", "Dear diary\nnothing"),
    ] {
        let wish = json!({"action": "import_macros", "file": name, "text": text});
        assert!(app.try_call("transceiver", wish).is_err(), "{text}");
    }
    let missing = json!({"action": "import_macros", "file": app.home.join("missing")});
    assert!(app.try_call("transceiver", missing).is_err());
}

#[gpui::test]
fn macros_come_from_ham_radio_deluxe(cx: &mut TestAppContext) {
    let mut app = connected(cx);
    let text = "[Evening net]\r\nGroup=Macros: Nets\r\nDescription=On Mondays\r\nEntry1=Frequency: 3.650.000\r\n\
        Entry2=Dropdown Button: Mode: LSB\r\nEntry3=Advanced / Slider: AF gain: 35\r\nEntry4=Standard Button: Coffee: ON\r\n\
        [Commands]\r\nCAT Command=# USB\\n06-01\\n@ 100\r\n";
    let path = app.home.join("HRD Macros - IC-7300.txt");
    std::fs::write(&path, text).unwrap();
    let done = app.call(
        "transceiver",
        json!({"action": "import_macros", "file": path}),
    );
    let report = &done["report"];
    assert_eq!(
        (&report["taken"], &report["notes"]),
        (&json!(2), &json!([])),
        "{done:#}"
    );
    assert_eq!(report["not_understood"].as_array().unwrap().len(), 1);
    assert_eq!(report["to_check"][0]["step"], "af 35");
    let all = app.look(|s| s.macros());
    assert_eq!(
        (all[0].group.as_str(), all[0].about.as_str()),
        ("Macros: Nets", "On Mondays")
    );
    assert_eq!(all[0].radio, "Icom IC-7300");
    assert!(
        all[0]
            .steps
            .ends_with("# Not understood: Standard Button: Coffee: ON"),
        "{}",
        all[0].steps
    );
    assert_eq!(run(&mut app, "Evening net"), "Evening net: done");
    let state = app.call("transceiver", json!({}));
    assert_eq!(
        (&state["frequency_hz"], &state["mode"]),
        (&json!(3.65e6), &json!("LSB"))
    );
    assert_eq!(run(&mut app, "Commands"), "Commands: done");

    // A radio that is not known here, and only commands.
    let wish = json!({"action": "import_macros", "file": "HRD Custom Defs - TX-1.txt", "text": "MD2\nFA00050150000\n"});
    let done = app.call("transceiver", wish);
    assert_eq!(
        done["report"]["notes"].as_array().unwrap().len(),
        1,
        "{done}"
    );
    let last = app.look(|s| s.macros().pop().unwrap());
    assert_eq!(
        (last.radio.as_str(), last.steps.as_str()),
        ("", "MD2\nFA00050150000")
    );
}

#[gpui::test]
fn everything_on_the_wire_is_shown(cx: &mut TestAppContext) {
    let mut app = connected(cx);
    let trace = json!({"action": "trace"});
    assert_eq!(app.call("transceiver", trace.clone())["just_begun"], true);
    app.call(
        "transceiver",
        json!({"action": "command", "command": "14-01-00"}),
    );
    until(&mut app, "answer", |s| {
        s["last_command"] == "14-01-00: 14-01-00"
    });
    let lines = app.call("transceiver", trace)["lines"].clone();
    assert!(lines.to_string().contains("14 01 00"), "{lines}");
    app.look(|s| {
        assert!(
            s.trace_text().contains("sent  14 01 00 | ..."),
            "{}",
            s.trace_text()
        );
        s.hold_trace();
        s.toggle_trace();
    });
    app.wait(0.1);
    assert!(app.look(|s| s.trace_lines(10).is_empty()));
}

/// The menu goes the way of the page Menu, whatever the radio calls its settings.
#[gpui::test]
fn a_macro_changes_the_menu(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    for (model, step, number, value) in [
        ("Icom IC-7300", "menu 0031 07", "31", "07"),
        ("Kenwood TS-590S", "menu 003 5", "3", "5"),
    ] {
        connect(&mut app, model);
        save(&mut app, "Menu", step);
        assert_eq!(run(&mut app, "Menu"), "Menu: done");
        until(&mut app, "the setting is read again", |s| {
            s["menu_values"][number] == value
        });
        app.call("transceiver", json!({"action": "disconnect"}));
        until(&mut app, "disconnected", |s| s["connected"] == false);
        app.call(
            "transceiver",
            json!({"action": "delete_macro", "macro": "Menu"}),
        );
    }
    // This one has no menu that can be reached.
    connect(&mut app, "Icom IC-706MkIIG");
    save(&mut app, "Menu", "menu 1 1");
    assert!(run(&mut app, "Menu").contains("line 1"));
}

/// Types a macro like a person, line by line.
#[gpui::test]
fn steps_are_typed_as_a_text(cx: &mut TestAppContext) {
    let mut app = connected(cx);
    app.look(|s| {
        s.show(Screen::Rig);
        s.set_option(PAGE, "Macros");
        s.edit_macro(None);
    });
    app.wait(0.1);
    let keys = |app: &mut Running, keys: &str| {
        app.cx.simulate_keystrokes(keys);
        app.wait(0.05);
    };
    let write = |app: &mut Running, text: &str| {
        app.cx.simulate_input(text);
        app.wait(0.05);
    };
    write(&mut app, "Typed");
    app.look(|s| {
        assert_eq!(s.text(NAME), "Typed");
        s.go_to_line(0);
    });
    write(&mut app, "mode USB");
    keys(&mut app, "enter");
    write(&mut app, "powr 5");
    app.look(|s| {
        assert_eq!(s.text(LINE), "powr 5");
        s.save_editor();
        let problem = s
            .radio_macros
            .editor
            .as_ref()
            .unwrap()
            .problem
            .clone()
            .unwrap();
        assert!(problem.starts_with("Line 2"), "{problem}");
        s.edit(LINE);
    });
    keys(&mut app, "backspace backspace backspace");
    write(&mut app, "er 5");
    // An empty line goes away with the key that deletes.
    keys(&mut app, "enter backspace up up");
    assert_eq!(app.look(|s| s.text(LINE).to_string()), "mode USB");
    app.look(|s| {
        let af = s
            .settable_controls()
            .into_iter()
            .find(|c| c.name == "af")
            .unwrap();
        s.choose_step(&af);
        s.move_line(true);
        s.save_editor();
        assert!(s.radio_macros.editor.is_none());
        let steps = s.macros().pop().unwrap().steps;
        assert!(steps.starts_with("mode USB\npower 5\naf "), "{steps}");
        // A copy, the other way round, and back.
        s.copy_radio_macro(0);
        assert_eq!(s.macros()[1].name, "Typed 2");
        s.move_radio_macro(1, false);
        assert_eq!(s.macros()[0].name, "Typed 2");
        s.forget_macro(0);
        s.undo_macros();
        assert_eq!(s.macros().len(), 2);
    });
}

/// The page can be pressed anywhere, on every device.
#[gpui::test]
fn everything_about_macros_can_be_pressed(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut own = TestAppContext::single();
        let mut app = Running::start(&mut own, device);
        connect(&mut app, "Icom IC-7300");
        for (name, group) in [("Low", "Home"), ("High", "Away"), ("Long pause", "Home")] {
            app.call(
                "transceiver",
                json!({"action": "save_macro", "macro": name, "steps": "af 10\n@ 100\n# x", "group": group, "description": "Text"}),
            );
        }
        app.call(
            "transceiver",
            json!({"action": "import_macros", "file": "HRD Macros - Kettle.txt", "text": "[A]\nEntry1=Advanced / Slider: AF gain: 5\nwhat is this"}),
        );
        let page = |s: &mut crate::station::Station| {
            s.show(Screen::Rig);
            s.set_option(PAGE, "Macros");
        };
        app.press(45, page);
        app.press(45, move |s| {
            page(s);
            if s.radio_macros.editor.is_none() {
                let first = s.macros().first().cloned();
                s.edit_macro(first);
            }
            if let Some(editor) = &mut s.radio_macros.editor {
                editor.adding = Some("agc".into());
            }
        });
        own.quit();
    }
    let _ = cx;
}

/// What the page says has a translation.
#[gpui::test]
fn the_page_speaks_other_languages(cx: &mut TestAppContext) {
    use crate::words::tests;
    for language in ["Deutsch", "T\u{fc}rk\u{e7}e"] {
        let mut own = TestAppContext::single();
        let mut app = Running::start(&mut own, Device::Computer);
        connect(&mut app, "Icom IC-7300");
        app.call(
            "set",
            json!({"values": {"Language": language, "Show info buttons": true}}),
        );
        app.listen();
        tests::missed();
        app.look(|s| {
            s.show(Screen::Rig);
            s.set_option(PAGE, "Macros");
        });
        app.wait(0.1);
        save(&mut app, "Aa", "af 10");
        save(&mut app, "Bb", "af 500");
        run(&mut app, "Aa");
        run(&mut app, "Bb");
        app.call(
            "transceiver",
            json!({"action": "import_macros", "file": "HRD Macros - Kettle.txt", "text": "[A]\nEntry1=Advanced / Slider: AF gain: 5\nwhat is this\n[B]\nMD2"}),
        );
        app.look(|s| {
            s.radio_macros.arranging = true;
            s.radio_macros.choosing = true;
            s.toggle_trace();
        });
        app.wait(0.1);
        for adding in ["agc", "nb", "mode", "macro"] {
            app.look(|s| {
                s.edit_macro(None);
                s.texts.insert(LINE, "powr 5".into());
                s.editing = None;
                s.save_editor();
                s.radio_macros.editor.as_mut().unwrap().adding = Some(adding.into());
            });
            app.wait(0.1);
        }
        for (_, help) in crate::transceiver::macros::HELP {
            app.look(|_| crate::words::t(*help));
        }
        let words = |t: &String| {
            let small = |w: &&str| w.len() > 3 && w.chars().all(|c| c.is_ascii_lowercase());
            t.split(' ').filter(small).count()
        };
        let mut missed = app.look(|_| tests::missed());
        missed.retain(|t| words(t) > 0);
        assert!(missed.is_empty(), "{language}: {missed:#?}");
        own.quit();
    }
    let _ = cx;
}
