// SPDX-License-Identifier: MPL-2.0

//! Macros: what is filled in and done, their options and sets, the window for them, their files, and what other programs
//! can do with them.

use std::time::{Duration, Instant};

use gpui::TestAppContext;
use perfect_sdr_engine::pluto::made_up::{MadeUp, Setup};
use serde_json::{Value, json};

use super::on_air::{allow, connected, listen};
use super::{Device, Running, transceiver};
use crate::log_tools::{EXCHANGE, RUNS};
use crate::macros::{ALL, BUTTON, LISTS, TITLE, VIEW, WORDS, fields};
use crate::outgoing::TEXT;
use crate::station::{Dialog, Screen};
use crate::tablet::quick_log::LINE;

const DIAL: f64 = 145.1e6;

fn preview(app: &mut Running, text: &str) -> String {
    let done = app.call("macros", json!({"action": "preview", "text": text}));
    done["text"].as_str().unwrap().into()
}

fn save(app: &mut Running, title: &str, text: &str, more: Value) {
    let mut call = json!({"action": "save", "title": title, "text": text});
    call.as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    app.call("macros", call);
}

fn press(app: &mut Running, title: &str) -> Value {
    app.call("macros", json!({"action": "press", "title": title}))
}

fn is_over(state: &Value) -> bool {
    state["sending_text"]["running"] == json!(false)
}

/// A radio that sends into a recording, in Morse code.
fn in_morse(cx: &mut TestAppContext) -> (Running, MadeUp) {
    let radio = MadeUp::start(Setup::default()).unwrap();
    let mut app = connected(cx, &radio);
    listen(&mut app, 145.05e6, "CW");
    app.call("set", json!({"values": {"Morse speed": "40 wpm"}}));
    app.look(|s| s.outgoing.is_open = true);
    (app, radio)
}

#[gpui::test]
fn every_field_is_filled_in(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.call(
        "set",
        json!({"values": {
            "Callsign": "Q0AAA", "Grid locator": "KN41", "Operator name": "Ada", "My radio": "Own radio",
            "My age": "42", "My e-mail": "me@example.com", "Other text 4": "four",
            fields::NUMBER: "7",
        }}),
    );
    app.look(|s| s.texts.insert(LINE, "Q2XYZ 579 589 Bob Miller JO62".into()));
    for (text, wanted) in [
        ("{mycall} <my:callsign>", "Q0AAA Q0AAA"),
        ("{myname} {mygrid}", "Ada KN41"),
        (
            "{myradio} {myage} {myemail} {myother4}",
            "Own radio 42 me@example.com four",
        ),
        ("a{myclubs}b", "ab"),
        ("{program}", "Perfect SDR"),
        ("{call} de {his:call}", "Q2XYZ de Q2XYZ"),
        ("{rst} {rstin}", "579 589"),
        ("{grid}", "JO62"),
        ("{number}{next} {number}{previous} {number}", "007 008 007"),
        ("{contacts} {modecontacts}", "0 0"),
        ("Age: {age}\nend", "end"),
        ("{sn}{imd}{url}{iota}.", "."),
        ("{band}", "2m"),
        ("5<9 <SK>", "5<9 <SK>"),
    ] {
        assert_eq!(preview(&mut app, text), wanted, "{text}");
    }
    let name = preview(&mut app, "{name}");
    app.call("set", json!({"values": {fields::FIRST_NAME: true}}));
    assert_eq!(preview(&mut app, "{name}"), name.split(' ').next().unwrap());
    // What a clock says has its usual form.
    for (text, wanted) in [
        ("{date}", "0000-00-00"),
        ("{localdate}", "0000-00-00"),
        ("{time}", "00:00"),
        ("{localtime}", "00:00"),
        ("{timelong}", "00:00:00"),
        ("{localtimelong}", "00:00:00"),
    ] {
        let done = preview(&mut app, text).replace(|c: char| c.is_ascii_digit(), "0");
        assert_eq!(done, wanted, "{text}");
    }
    // None of them is unknown.
    for field in fields::FIELDS {
        let text = match field.name {
            "file" => continue,
            name => format!("x{{{name}}}"),
        };
        let done = app.try_call("macros", json!({"action": "preview", "text": text}));
        if let Err(why) = done {
            assert!(!why.contains("Nobody knows"), "{why}");
        }
    }
    app.call("set", json!({"values": {EXCHANGE: ""}}));
    for text in [
        "{nothing}",
        "<my:nothing>",
        "{exchange}",
        "{lastsent}",
        "{file}",
        "{mycall",
    ] {
        assert!(
            app.try_call("macros", json!({"action": "preview", "text": text}))
                .is_err(),
            "{text}"
        );
    }
    // In a contest the number and the exchange follow from the logbook.
    app.call("set", json!({"values": {EXCHANGE: "# KN41"}}));
    app.look(|s| s.toggle(RUNS));
    assert_eq!(preview(&mut app, "{exchange}"), "001 KN41");
    assert_eq!(preview(&mut app, "{number}{log} {number}"), "001 002");
}

#[gpui::test]
fn a_program_reads_only_files_of_the_app(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let folder = crate::files::folder(crate::files::Folder::Documents).unwrap();
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("weather.txt"), "Sunny {stop}\r\n21 degrees\r\n").unwrap();
    // Nothing in it is a field.
    assert_eq!(
        preview(&mut app, "{file:weather.txt} k"),
        "Sunny stop\n21 degrees k"
    );
    let other = app.home.join("secret.txt");
    std::fs::write(&other, "secret").unwrap();
    let text = format!("{{file:{}}}", other.display());
    let call = json!({"action": "preview", "text": text});
    assert!(app.try_call("macros", call).is_err());
    // The person in front of it can.
    let done = app.look(|s| s.fill_in(&text, "CW"));
    assert_eq!(done.unwrap(), "secret");
}

#[gpui::test]
fn the_options_say_how_it_is_sent(cx: &mut TestAppContext) {
    let (mut app, radio) = in_morse(cx);
    assert!(allow(&mut app));
    app.look(|s| s.texts.insert(LINE, "Q2XYZ".into()));
    save(&mut app, "Plain", "EE {call}", json!({}));
    save(&mut app, "Waits", "later", json!({"only_into_field": true}));
    save(
        &mut app,
        "Waits on a new line",
        "last",
        json!({"only_into_field": true, "new_line": true}),
    );
    save(
        &mut app,
        "Clears",
        "new",
        json!({"only_into_field": true, "clear_field": true}),
    );
    press(&mut app, "Waits");
    press(&mut app, "Waits on a new line");
    assert_eq!(app.look(|s| s.text(TEXT).to_string()), "later\nlast");
    assert!(is_over(&app.state()));
    press(&mut app, "Clears");
    assert_eq!(app.look(|s| s.text(TEXT).to_string()), "new");

    // What is sent does not touch the field, unless it says so.
    press(&mut app, "Plain");
    assert_eq!(app.look(|s| s.text(TEXT).to_string()), "new");
    app.until("it is not sent", |s| {
        s["sending_text"]["text"] == "EE Q2XYZ" && s["sending_text"]["running"] == true
    });
    app.until("it does not end", |s| is_over(s) && radio.is_silent());
    save(&mut app, "Plain", "EE", json!({"clear_field": true}));
    press(&mut app, "Plain");
    assert_eq!(app.look(|s| s.text(TEXT).to_string()), "");
    app.until("it does not end", is_over);
}

#[gpui::test]
fn what_a_macro_does_comes_after_its_text(cx: &mut TestAppContext) {
    let (mut app, _radio) = in_morse(cx);
    app.look(|s| s.texts.insert(LINE, "Q2XYZ 579 589 Bob".into()));
    save(
        &mut app,
        "Goodbye",
        "TU {call} {number}{log}{next}{erase}",
        json!({}),
    );
    app.look(|s| s.texts.insert(TEXT, "rest".into()));
    press(&mut app, "Goodbye");
    // While it is sent the contact is still open.
    assert_eq!(app.look(|s| s.contacts.len()), 0);
    app.until("it does not end", is_over);
    app.wait(0.2);
    let (count, line, number, field) = app.look(|s| {
        (
            s.contacts.len(),
            s.text(LINE).to_string(),
            s.text(fields::NUMBER).to_string(),
            s.text(TEXT).to_string(),
        )
    });
    assert_eq!((count, line.as_str(), number.as_str()), (1, "", "2"));
    assert_eq!(field, "");
    assert_eq!(preview(&mut app, "{contacts} {lastsent}"), "1 TU Q2XYZ 001");

    // Without a text it is done at once.
    save(&mut app, "Back", "{previous}", json!({}));
    press(&mut app, "Back");
    assert_eq!(app.look(|s| s.text(fields::NUMBER).to_string()), "1");
    app.look(|s| s.texts.insert(LINE, "Q3".into()));
    save(&mut app, "Empty", "{newcontact}{eraserx}", json!({}));
    press(&mut app, "Empty");
    assert_eq!(app.look(|s| s.text(LINE).to_string()), "");
    // Without a callsign nothing can be saved, and nothing is sent with an empty one.
    save(&mut app, "Only log", "{log}", json!({}));
    save(&mut app, "Nothing", " ", json!({}));
    for title in ["Only log", "Nothing"] {
        let call = json!({"action": "press", "title": title});
        assert!(app.try_call("macros", call).is_err(), "{title}");
    }
    // Commands that make no sense stop it before anything is sent.
    save(&mut app, "Wrong", "TEST {{radio\nfly 3\n}}", json!({}));
    let call = json!({"action": "press", "title": "Wrong"});
    let error = app.try_call("macros", call).unwrap_err();
    assert!(error.contains("no command"), "{error}");
    assert!(is_over(&app.state()));
}

#[gpui::test]
fn who_stops_it_stops_what_follows_too(cx: &mut TestAppContext) {
    let (mut app, _radio) = in_morse(cx);
    app.look(|s| s.texts.insert(LINE, "Q2XYZ".into()));
    save(
        &mut app,
        "Long",
        "a text that is long enough to be stopped{log}",
        json!({}),
    );
    press(&mut app, "Long");
    app.wait(0.3);
    app.tap("escape");
    app.until("it does not stop", is_over);
    app.wait(0.5);
    assert_eq!(app.look(|s| s.contacts.len()), 0);
    // The transmitter takes a moment to end what it was sending, and nothing new begins until then.
    let limit = Instant::now() + Duration::from_secs(60);
    while app.look(|s| s.is_testing()) {
        assert!(Instant::now() < limit, "the transmitter does not end");
        std::thread::sleep(Duration::from_millis(10));
        app.wait(0.1);
    }
    // It also ends what is behind the word.
    save(&mut app, "Short", "E {stop} never", json!({}));
    let state = press(&mut app, "Short");
    assert_eq!(state["sending"]["text"], "E");
    app.until("it does not end", is_over);
}

#[gpui::test]
fn a_macro_comes_again_until_somebody_answers(cx: &mut TestAppContext) {
    let (mut app, _radio) = in_morse(cx);
    save(&mut app, "Calls", "E{repeat:2}", json!({}));
    press(&mut app, "Calls");
    app.until("it does not end", is_over);
    app.wait(0.2);
    let waits = app.look(|s| s.macro_waits());
    assert!(waits.is_some_and(|s| s <= 2), "{waits:?}");
    app.until("it does not come again", |s| !is_over(s));
    app.until("it does not end again", is_over);
    app.wait(0.2);
    // A button shows that it waits.
    app.look(|s| s.show(Screen::Receive));
    app.listen();
    assert!(app.heard().iter().any(|n| n.name.starts_with("Again in")));
    // Whoever begins to type is not interrupted.
    app.look(|s| s.edit(LINE));
    app.look(|s| s.texts.insert(LINE, "Q".into()));
    app.wait(0.1);
    assert_eq!(app.look(|s| s.macro_waits()), None);
    app.wait(3.0);
    assert!(is_over(&app.state()));

    app.look(|s| s.texts.insert(LINE, String::new()));
    press(&mut app, "Calls");
    app.until("it does not end", is_over);
    app.wait(0.2);
    assert!(app.look(|s| s.macro_waits()).is_some());
    app.tap("escape");
    assert_eq!(app.look(|s| s.macro_waits()), None);
}

#[gpui::test]
fn text_in_a_digital_mode_logs_where_the_word_stands(cx: &mut TestAppContext) {
    let radio = MadeUp::start(Setup::default()).unwrap();
    let mut app = connected(cx, &radio);
    listen(&mut app, DIAL, "USB");
    app.call(
        "digital",
        json!({"on": true, "mode": "PSK31", "signal_hz": DIAL + 1_000.0}),
    );
    app.look(|s| s.texts.insert(LINE, "Q2XYZ 599 599".into()));
    let rest = "and this goes on for quite a while after it was saved";
    save(
        &mut app,
        "Middle",
        &format!("{{call}} tu {{log}} {rest}"),
        json!({}),
    );
    press(&mut app, "Middle");
    let mut left = 0;
    for _ in 0..4_000 {
        app.wait(0.05);
        left = app.look(|s| s.letters_left());
        if app.look(|s| s.contacts.len()) == 1 {
            break;
        }
    }
    assert_eq!(app.look(|s| s.contacts.len()), 1);
    // Not at the beginning, and not only at the end.
    assert!((10..=rest.len()).contains(&left), "{left}");
    app.look(|s| s.stop_outgoing());
    app.until("it does not end", is_over);
}

#[gpui::test]
fn keys_press_what_the_mode_shows(cx: &mut TestAppContext) {
    let (mut app, _radio) = in_morse(cx);
    app.call("macros", json!({"action": "new set", "set": "Keys"}));
    for i in 1..=14 {
        save(
            &mut app,
            &format!("Macro {i}"),
            "E",
            json!({"button": format!("M{i}")}),
        );
    }
    app.call(
        "macros",
        json!({"action": "save", "place": 1, "modes": "psk"}),
    );
    app.call(
        "macros",
        json!({"action": "save", "place": 2, "shown": false}),
    );
    let list = app.call("macros", json!({}));
    let keys: Vec<_> = list["macros"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["key"].clone())
        .collect();
    assert_eq!(keys[..3], [json!(null), json!(null), json!("F1")]);
    assert_eq!((&keys[12], &keys[13]), (&json!("F11"), &json!("F12")));
    app.call(
        "macros",
        json!({"action": "save", "place": 13, "text": "F{mycall}"}),
    );
    app.look(|s| s.show(Screen::Receive));
    // F11 belongs to the macro and does not fill the screen.
    app.tap("f11");
    app.until("the key does nothing", |s| {
        s["sending_text"]["text"] == "FQ0AAA"
    });
    app.until("it does not end", is_over);
    // Its number is that of the key.
    app.call("macros", json!({"action": "save", "place": 3, "text": "S"}));
    app.call("digital", json!({"ready": 1}));
    assert_eq!(app.state()["sending_text"]["text"], "S");
    app.until("it does not end", is_over);
    for number in [0, 13] {
        assert!(app.try_call("digital", json!({"ready": number})).is_err());
    }
    // In the other mode the first one is there.
    listen(&mut app, DIAL, "USB");
    app.call("digital", json!({"on": true, "mode": "PSK31"}));
    let list = app.call("macros", json!({}));
    assert_eq!(list["macros"][0]["key"], "F1");
}

#[gpui::test]
fn texts_of_an_earlier_version_are_taken_over(cx: &mut TestAppContext) {
    let app = Running::start(cx, Device::Computer);
    let folder = crate::config::folder().unwrap();
    let path = folder.join("desktop.conf");
    let before = std::fs::read_to_string(&path).unwrap_or_default();
    let ready = "set.Ready text 2 = Mine: {call} hello = {mycall}\nset.Ready text 7 = \n";
    std::fs::write(&path, format!("{before}\n{ready}")).unwrap();
    assert!(!folder.join("macros.toml").exists());
    let mut app = app.start_again(cx);
    let list = app.call("macros", json!({}));
    assert_eq!(list["set"], "My texts");
    let second = &list["macros"][1];
    assert_eq!(second["text"], "{call} hello = {mycall}");
    assert_eq!(
        (&second["button"], &second["key"]),
        (&json!("Mine"), &json!("F2"))
    );
    // The others are as they were, and the keys behind the empty one stay the same.
    assert_eq!(list["macros"][7]["text"], "{call} {exchange}");
    assert!(folder.join("macros.toml").exists());
    // The next time it is not done again.
    app.call("macros", json!({"action": "delete", "place": 2}));
    app.wait(1.0);
    let mut app = app.start_again(cx);
    let list = app.call("macros", json!({}));
    assert_eq!(
        (&list["set"], list["macros"].as_array().unwrap().len()),
        (&json!("My texts"), 7)
    );
}

#[gpui::test]
fn sets_are_kept_in_a_file(cx: &mut TestAppContext) {
    let app = Running::start(cx, Device::Computer);
    let path = crate::config::folder().unwrap().join("macros.toml");
    let mut app = app.start_again(cx);
    // What nobody has changed is not written, so that later versions can bring better ones.
    assert!(!path.exists());
    app.call("macros", json!({"action": "copy set", "set": "Trip"}));
    save(
        &mut app,
        "Hill",
        "On a hill",
        json!({"group": "Trip", "modes": "CW, PSK", "signal_goes_on": true}),
    );
    let list = app.call("macros", json!({}));
    assert_eq!(list["set"], "Trip");
    let mut app = app.start_again(cx);
    let again = app.call("macros", json!({}));
    assert_eq!(
        (&again["set"], &again["sets"]),
        (&list["set"], &list["sets"])
    );
    let last = again["macros"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(
        (&last["title"], &last["signal_goes_on"]),
        (&json!("Hill"), &json!(true))
    );
    assert_eq!(last["modes"], json!(["CW", "PSK"]));

    // For somebody else, and back again.
    let file = app.home.join("trip.toml");
    app.call("macros", json!({"action": "save file", "file": file}));
    assert!(
        app.try_call("macros", json!({"action": "save file", "file": file}))
            .is_err()
    );
    let loaded = app.call("macros", json!({"action": "load file", "file": file}));
    assert_eq!(loaded["set"], "Trip 2");
    assert_eq!(
        loaded["macros"].as_array().unwrap().len(),
        again["macros"].as_array().unwrap().len()
    );
    let done = app.call("macros", json!({"action": "save file"}));
    assert!(
        done["done"]
            .as_str()
            .unwrap()
            .ends_with("Macros Trip 2.toml"),
        "{done}"
    );

    // Those of another program.
    let other = app.home.join("other.xml");
    let text = "<Macros><Macro><Title>Hi</Title><Definition>&lt;his:name&gt; hi</Definition></Macro></Macros>";
    std::fs::write(&other, text).unwrap();
    let loaded = app.call("macros", json!({"action": "load file", "file": other}));
    assert_eq!(
        (&loaded["set"], &loaded["macros"][0]["text"]),
        (&json!("other"), &json!("<his:name> hi"))
    );
    std::fs::write(&other, "<a>nothing</a>").unwrap();
    let error = app.try_call("macros", json!({"action": "load file", "file": other}));
    assert!(error.unwrap_err().contains("no macros"));

    // A damaged file stays beside the new one.
    std::fs::write(&path, "damaged = [").unwrap();
    let mut app = app.start_again(cx);
    assert_eq!(app.call("macros", json!({}))["set"], "General");
    assert!(path.with_extension("toml.damaged").exists());
}

#[gpui::test]
fn programs_can_change_everything(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let titles = |list: &Value| -> Vec<String> {
        let all = list["macros"].as_array().unwrap().iter();
        all.map(|m| m["title"].as_str().unwrap().into()).collect()
    };
    app.call("macros", json!({"action": "new set", "set": "One"}));
    for title in ["a", "b", "c"] {
        save(&mut app, title, title, json!({}));
    }
    let list = app.call("macros", json!({"action": "move", "title": "c", "to": 1}));
    assert_eq!(titles(&list), ["c", "a", "b"]);
    let list = app.call("macros", json!({"action": "copy", "place": 2}));
    assert_eq!(titles(&list), ["c", "a", "a", "b"]);
    let list = app.call("macros", json!({"action": "delete", "place": 1}));
    assert_eq!(titles(&list), ["a", "a", "b"]);
    app.call("macros", json!({"action": "new set", "set": "Two"}));
    save(&mut app, "d", "d", json!({}));
    let list = app.call("macros", json!({"action": "take over", "set": "one"}));
    assert_eq!(titles(&list), ["d", "a", "b"]);
    let replace = json!({"action": "take over", "set": "One", "replace": true});
    assert_eq!(titles(&app.call("macros", replace)), ["a", "a", "b"]);
    let list = app.call("macros", json!({"action": "rename set", "set": "Three"}));
    assert_eq!(list["set"], "Three");
    let list = app.call("macros", json!({"action": "delete set", "set": "Three"}));
    assert!(!list["sets"].to_string().contains("Three"), "{list}");
    app.call("macros", json!({"action": "use set", "set": "general"}));
    app.call("macros", json!({"action": "delete", "place": 1}));
    let list = app.call("macros", json!({"action": "reset"}));
    assert!(list["sets"].to_string().contains("One"));
    app.call("macros", json!({"action": "use set", "set": "General"}));
    assert_eq!(app.call("macros", json!({}))["macros"][0]["key"], "F1");
    let fields = app.call("macros", json!({"action": "fields"}));
    assert!(fields["fields"].as_array().unwrap().len() > 60);
    for wrong in [
        json!({"action": "fly"}),
        json!({"action": "press", "title": "nobody"}),
        json!({"action": "press", "place": 999}),
        json!({"action": "use set", "set": "nobody"}),
        json!({"action": "save"}),
        json!({"action": "save", "title": "x", "text": "{call"}),
        json!({"action": "save", "title": "x", "text": "y", "modes": "nobody"}),
        json!({"action": "save", "title": "x", "new_line": "perhaps"}),
        json!({"action": "move", "place": 1}),
        json!({"action": "load file", "file": "/nowhere.xml"}),
        json!({"action": "take over", "set": "General"}),
    ] {
        assert!(app.try_call("macros", wrong.clone()).is_err(), "{wrong}");
    }
}

#[gpui::test]
fn macros_are_changed_in_their_window(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = Running::start(cx, device);
        app.call("set", json!({"values": {"Callsign": "Q0AAA"}}));
        app.call("show", json!({"window": "macros"}));
        assert_eq!(app.state()["window"], "macros", "{device:?}");
        app.listen();
        assert!(app.unnamed().is_empty(), "{device:?}");
        app.look(|s| s.insert_into_macro("DE {mycall}"));
        app.wait(0.1);
        assert!(app.unnamed().is_empty(), "{device:?}");
        for part in 0..5 {
            app.look(|s| s.show_macro_part(part));
            app.wait(0.05);
            assert!(app.unnamed().is_empty(), "{device:?} {part}");
        }
        // The keys work where the caret is.
        for key in ["home", "x", "enter", "y", "end", "k", "left", "z", "delete"] {
            app.tap(key);
        }
        assert_eq!(app.look(|s| s.text(WORDS).to_string()), "x\nyDE {mycall}z");
        for key in ["up", "q", "down", "home", "backspace", "right", "right"] {
            app.tap(key);
        }
        let text = app.look(|s| s.text(WORDS).to_string());
        assert!(
            text.contains('q') && !text.contains('\n'),
            "{device:?}: {text}"
        );
        app.look(|s| {
            s.texts.insert(WORDS, "DE {mycall}".into());
            s.texts.insert(TITLE, "Mine".into());
            s.texts.insert(BUTTON, "Me".into());
        });
        app.wait(0.1);
        let shown = app.heard();
        assert!(shown.iter().any(|n| n.name == "Save"), "{device:?}");
        app.look(|s| s.save_macro_draft()).unwrap();
        let list = app.call("macros", json!({}));
        assert!(
            list["macros"].to_string().contains("\"Mine\""),
            "{device:?}"
        );
        app.look(|s| s.close_dialog());
        assert_eq!(app.look(|s| s.dialog), None);
        // And it can be left without a change.
        app.look(|s| s.change_macro(0));
        assert_eq!(app.look(|s| s.dialog), Some(Dialog::Macros));
    }
}

/// Presses everything in the window, first in the list and then in the editor.
#[gpui::test]
fn everything_in_the_window_can_be_pressed(cx: &mut TestAppContext) {
    for device in [Device::Computer, Device::Ipad, Device::Iphone] {
        let mut app = Running::start(cx, device);
        app.call("show", json!({"window": "macros"}));
        app.press(7, |s| s.open_macros());
        app.press(7, |s| s.change_macro(1));
    }
}

#[gpui::test]
fn buttons_are_shown_in_every_way(cx: &mut TestAppContext) {
    let (mut app, _radio) = in_morse(cx);
    app.look(|s| s.show(Screen::Receive));
    app.listen();
    let names = |app: &mut Running| -> Vec<String> {
        app.wait(0.1);
        app.heard().into_iter().map(|n| n.name).collect()
    };
    save(
        &mut app,
        "Signs",
        "E",
        json!({"signal_goes_on": true, "group": "Own"}),
    );
    let all = names(&mut app);
    assert!(all.iter().any(|n| n == "CQ x2"), "{all:?}");
    assert!(all.iter().any(|n| n == "Signs, signal goes on"), "{all:?}");
    app.look(|s| s.set_option(VIEW, LISTS));
    let all = names(&mut app);
    assert!(all.iter().any(|n| n.starts_with("Own")), "{all:?}");
    assert!(!all.iter().any(|n| n.starts_with("Signs")), "{all:?}");
    let list = app.look(|s| s.macro_list("Macros of Own")).unwrap();
    assert_eq!(list.len(), 1);
    app.look(|s| (list[0].2)(s));
    app.until("the list does nothing", |s| {
        s["sending_text"]["text"] == "E"
    });
    app.until("it does not end", is_over);
    app.look(|s| s.set_option(VIEW, ALL));
    let all = names(&mut app);
    assert!(all.iter().any(|n| n.starts_with("Signs")), "{all:?}");
    let sets = app.look(|s| s.macro_list("Macro set")).unwrap();
    app.look(|s| (sets[1].2)(s));
    assert_eq!(app.call("macros", json!({}))["set"], "Contest");
}

#[gpui::test]
fn a_macro_sets_the_transceiver(cx: &mut TestAppContext) {
    let (mut app, told) = transceiver::connected(cx);
    let text = "{{radio\n# Quieter\nset volume = 30 // remark\npress noise blanker\nmode CW\n}}";
    save(&mut app, "Setup", text, json!({}));
    told.lock().unwrap().clear();
    press(&mut app, "Setup");
    app.until("the radio does not follow", |_| {
        let told = told.lock().unwrap();
        ["AG0077", "NB1", "MD3"]
            .iter()
            .all(|c| told.iter().any(|t| t == c))
    });
    save(&mut app, "Wrong", "{{radio\nset Nothing = 3\n}}", json!({}));
    let error = app
        .try_call("macros", json!({"action": "press", "title": "Wrong"}))
        .unwrap_err();
    assert!(error.contains("has no \"Nothing\""), "{error}");

    // What somebody changes there is written down.
    app.look(|s| s.insert_into_macro(""));
    app.look(|s| s.record_radio());
    app.look(|s| s.set_control_from_text("Volume", "50"))
        .unwrap();
    app.look(|s| s.set_control_from_text("Volume", "40"))
        .unwrap();
    app.look(|s| s.set_transceiver_mode("USB")).unwrap();
    app.look(|s| s.stop_recording_radio());
    let text = app.look(|s| s.text(WORDS).to_string());
    assert_eq!(text, "{{radio\nset Volume = 40\nmode USB\n}}\n");
}

#[gpui::test]
fn a_signal_is_centered_and_goes_back(cx: &mut TestAppContext) {
    let radio = MadeUp::start(Setup::default()).unwrap();
    let mut app = connected(cx, &radio);
    listen(&mut app, DIAL, "USB");
    app.call(
        "digital",
        json!({"on": true, "mode": "PSK31", "signal_hz": DIAL + 700.0}),
    );
    app.wait(0.2);
    save(
        &mut app,
        "Center",
        "{{radio\ncenter-on 1500\nfilter 500\n}}",
        json!({}),
    );
    save(&mut app, "Back", "{{radio\ncenter-off\n}}", json!({}));
    press(&mut app, "Center");
    app.wait(0.2);
    let dial = |app: &mut Running| app.look(|s| s.receiver().map(|r| (r.frequency, r.width)));
    let (hz, width) = dial(&mut app).unwrap();
    assert!((hz - (DIAL - 800.0)).abs() < 2.0, "{hz}");
    assert!((width - 0.5).abs() < 0.01, "{width}");
    press(&mut app, "Back");
    app.wait(0.2);
    assert!((dial(&mut app).unwrap().0 - DIAL).abs() < 2.0);
}
