// SPDX-License-Identifier: MPL-2.0

//! Memories with folders, quick marks and their names on the spectrum, in the whole app.

use gpui::{Modifiers, TestAppContext, point, px};
use serde_json::{Value, json};

use super::transceiver::{connected, has, until};
use super::{Device, Running, folder};
use crate::favorites::{BESIDE, ON_SCOPE, SIZE, USEFUL};
use crate::station::Mode;
use crate::transceiver::FOLLOW;

fn memories(app: &mut Running, folder: &str) -> Vec<Value> {
    let state = app.call("memory", json!({"action": "list", "group": folder}));
    state["memories"].as_array().unwrap().clone()
}

fn add(app: &mut Running, name: &str, hz: f64, folder: &str) -> String {
    let new =
        json!({"action": "add", "name": name, "frequency_hz": hz, "mode": "NFM", "group": folder});
    app.call("memory", new)["id"].as_str().unwrap().into()
}

fn marks(app: &mut Running) -> Vec<f64> {
    app.look(|s| s.quick_marks().iter().map(|m| m.0).collect())
}

#[gpui::test]
fn folders_hold_folders(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let berlin = add(&mut app, "One", 145.6e6, "Repeaters/Berlin");
    add(&mut app, "Two", 145.7e6, "Repeaters/Berlin/West");
    add(&mut app, "Three", 145.4e6, "Club");
    assert_eq!(memories(&mut app, "Repeaters/Berlin").len(), 2);
    app.call(
        "memory",
        json!({"action": "rename_folder", "group": "Repeaters/Berlin", "name": "Repeaters/City"}),
    );
    let names: Vec<Value> = memories(&mut app, "Repeaters/City")
        .iter()
        .map(|m| m["group"].clone())
        .collect();
    assert_eq!(names, ["Repeaters/City", "Repeaters/City/West"]);
    // Copied, not moved, and moved with set.
    let copy = app.call(
        "memory",
        json!({"action": "copy", "id": berlin, "group": "Club"}),
    );
    assert_ne!(copy["id"], berlin.as_str());
    assert_eq!(memories(&mut app, "Club").len(), 2);
    app.call(
        "memory",
        json!({"action": "set", "id": copy["id"], "group": "Club/Old"}),
    );
    // Up and down in their own order.
    app.look(|s| s.texts.insert(crate::favorites::FOLDER, "Club".into()));
    app.call("memory", json!({"action": "up", "id": copy["id"]}));
    let first = app.look(|s| s.shown_memories()[0].name.clone());
    assert_eq!(first, "One");
    // Hidden with everything in it.
    app.call(
        "memory",
        json!({"action": "hide_folder", "group": "Repeaters/City"}),
    );
    app.look(|s| {
        s.texts.insert(crate::favorites::FOLDER, String::new());
        assert!(
            !s.shown_memories()
                .iter()
                .any(|m| m.group.starts_with("Repeaters/City"))
        );
    });
    app.look(|s| s.save());
    let mut app = app.start_again(cx);
    assert!(app.look(|s| s.is_folder_hidden("Repeaters/City/West")));
    app.call(
        "memory",
        json!({"action": "show_folder", "group": "Repeaters/City"}),
    );
    // What is in a folder goes with it, as the question before says, and nothing else.
    let around = memories(&mut app, "Repeaters").len();
    app.call(
        "memory",
        json!({"action": "delete_folder", "group": "Repeaters/City"}),
    );
    let all = memories(&mut app, "Repeaters");
    assert!(all.len() < around && !all.iter().any(|m| m["name"] == "One"));
    assert_eq!(memories(&mut app, "Club").len(), 2);
    for wrong in [
        json!({"action": "add_folder", "group": USEFUL}),
        json!({"action": "rename_folder", "group": "Other", "name": "Mine"}),
        json!({"action": "delete_folder", "group": "nowhere"}),
        json!({"action": "add", "group": USEFUL}),
        json!({"action": "sing"}),
    ] {
        assert!(app.try_call("memory", wrong.clone()).is_err(), "{wrong}");
    }
}

#[gpui::test]
fn the_useful_list_can_be_hidden_and_restored(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let before = memories(&mut app, USEFUL);
    assert!(before.iter().any(|m| m["frequency_hz"] == 7.074e6));
    app.call("memory", json!({"action": "delete", "id": before[0]["id"]}));
    app.call("memory", json!({"action": "hide_folder", "group": USEFUL}));
    assert_eq!(memories(&mut app, USEFUL).len(), before.len() - 1);
    assert!(app.look(|s| s.is_folder_hidden(USEFUL)));
    app.call("memory", json!({"action": "restore_useful"}));
    assert!(!app.look(|s| s.is_folder_hidden(USEFUL)));
    assert_eq!(memories(&mut app, USEFUL), before);
    // They are not among the memories of the person.
    assert!(!app.state()["memories"].to_string().contains(USEFUL));
}

#[gpui::test]
fn files_go_out_and_come_back(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let new = app.call(
        "memory",
        json!({"action": "add", "name": "A, \"b\"", "frequency_hz": 145.6e6, "mode": "NFM", "group": "Club/Hill",
               "shift_hz": -600000, "tone": "88.5", "note": "On the hill", "filter_khz": 12.5}),
    );
    for form in ["json", "csv", "chirp"] {
        let file = app.call(
            "memory",
            json!({"action": "export", "group": "Club", "form": form}),
        );
        assert_eq!(file["memories"], 1);
        let first = memories(&mut app, "Club")[0]["id"].clone();
        app.call("memory", json!({"action": "delete", "id": first}));
        let words = app.call("memory", json!({"action": "import", "text": file["text"]}));
        assert!(words.as_str().unwrap().starts_with("1 memory"), "{words}");
        let all = app.look(|s| {
            s.memories
                .iter()
                .filter(|m| m.name.starts_with("A,"))
                .cloned()
                .collect::<Vec<_>>()
        });
        assert_eq!(all.len(), 1, "{form}");
        assert_eq!(
            (all[0].frequency, all[0].more.shift),
            (145.6e6, Some(-6e5)),
            "{form}"
        );
        assert_eq!(all[0].more.tone, "88.5", "{form}");
        if form != "chirp" {
            assert_eq!(all[0].name, new["name"].as_str().unwrap());
            assert_eq!(all[0].group, "Club/Hill");
            assert_eq!(all[0].more.width, Some(12.5));
        }
        // The same again adds nothing.
        app.call("memory", json!({"action": "import", "text": file["text"]}));
        assert_eq!(
            app.look(|s| s
                .memories
                .iter()
                .filter(|m| m.name.starts_with("A,"))
                .count()),
            1
        );
        // The next form begins with everything again.
        let id = all[0].id.clone();
        app.call("memory", json!({"action": "delete", "id": id}));
        let mut again = new.clone();
        let again = again.as_object_mut().unwrap();
        again.remove("id");
        again.insert("action".into(), json!("add"));
        app.call("memory", Value::Object(again.clone()));
    }
    // Lines that make no sense are named.
    let text = "Name,Frequency (MHz),Mode\nGood,7.1,LSB\nBad,none,LSB\n";
    let words = app.call("memory", json!({"action": "import", "text": text}));
    assert!(words.as_str().unwrap().contains("line 3"), "{words}");
}

/// An older version of the app knows only name, frequency, mode, folder and order, and writes those anew.
#[gpui::test]
fn old_and_new_versions_share_a_folder(cx: &mut TestAppContext) {
    let shared = folder("shared-memories");
    let _ = std::fs::remove_dir_all(&shared);
    std::fs::create_dir_all(&shared).unwrap();
    let mut app = Running::start(cx, Device::Computer);
    let new = app.call(
        "memory",
        json!({"action": "add", "name": "Hill", "frequency_hz": 145.6e6, "mode": "NFM", "shift_hz": -600000,
               "tone": "TSQL 88.5"}),
    );
    let id = new["id"].as_str().unwrap().to_string();
    let to = json!({"values": {"Sync folder": shared, "Keep data in": "A folder"}});
    app.call("set", to);
    app.wait(3.0);
    app.call("sync", json!({"action": "now"}));
    // The other device writes a file of its own, as versions before this one do, and a field of a later one.
    let time = (crate::station::now() * 1000.0) as u64 + 60_000;
    let fields = json!({"NAME": "Hill 2", "FREQUENCY_HZ": "145600000", "MODE": "NFM", "GROUP": "Repeaters",
                        "ORDER": "5", "LATER": "stays"});
    let line = json!({"id": id, "time": time, "fields": fields}).to_string() + "\n";
    let place = shared.join("Perfect SDR/memories");
    for _ in 0..100 {
        if place.is_dir() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
        app.wait(1.0);
    }
    std::fs::write(place.join("00aa11bb22cc33dd.jsonl"), line).unwrap();
    app.call("sync", json!({"action": "now"}));
    app.until("the new name is missing", |s| {
        s["memories"].to_string().contains("Hill 2")
    });
    let memory = app.look(|s| s.memory_by_id(&id).unwrap().clone());
    assert_eq!(
        (memory.more.shift, memory.more.tone.as_str()),
        (Some(-6e5), "TSQL 88.5")
    );
    // What this version does not know stays when it changes the memory.
    app.call(
        "memory",
        json!({"action": "set", "id": id, "name": "Hill 3"}),
    );
    let fields = app.look(|s| s.records.memory_fields(&id)).unwrap();
    assert_eq!(
        (fields["LATER"].as_str(), fields["NAME"].as_str()),
        ("stays", "Hill 3")
    );
    // With the memory goes what belongs to it.
    app.call("memory", json!({"action": "delete", "id": id}));
    assert!(
        app.look(|s| s.records.memory_fields(&format!("{BESIDE}{id}")))
            .is_none()
    );
    drop(app);
    let _ = std::fs::remove_dir_all(shared);
}

#[gpui::test]
fn a_memory_sets_receiver_and_transceiver(cx: &mut TestAppContext) {
    let (mut app, told) = connected(cx);
    let new = app.call(
        "memory",
        json!({"action": "add", "name": "DX", "frequency_hz": 14.195e6, "mode": "USB", "second_hz": 14.2e6,
               "power": 20, "controls": "nb=1; ptt=on; coffee=on", "filter_khz": 2.1}),
    );
    app.call("set", json!({"values": {FOLLOW: "Both ways"}}));
    // It says what the radio does not have, and still does the rest.
    let result = app.try_call("memory", json!({"action": "tune", "id": new["id"]}));
    assert!(result.unwrap_err().contains("some controls"));
    until(&mut app, "tuned", |s| {
        s["frequency_hz"] == 14.195e6
            && s["controls"]["b"]["value"].to_string().contains("14.2")
            && s["controls"]["nb"]["value"] == "1"
    });
    let rx = app.look(|s| {
        s.receiver()
            .map(|r| (r.frequency, r.mode, r.width))
            .unwrap()
    });
    assert_eq!(rx, (14.195e6, Mode::Usb, 2.1));
    assert!(!told.lock().unwrap().iter().any(|t| t.starts_with("TX")));
    assert!(has(&told, "FB00014200000"));

    // From the page of the transceiver only that one moves, with tone and shift.
    app.call("set", json!({"values": {FOLLOW: "Off"}}));
    let relay = app.call(
        "memory",
        json!({"action": "add", "name": "Relay", "frequency_hz": 29.66e6, "mode": "NFM", "shift_hz": -100000,
               "tone": "88.5"}),
    );
    app.call("show", json!({"screen": "Transceiver"}));
    app.wait(0.1);
    app.listen();
    let names = app.names();
    assert!(names.iter().any(|n| n.starts_with("Relay")), "{names:?}");
    app.call(
        "memory",
        json!({"action": "tune", "id": relay["id"], "transceiver": true}),
    );
    until(&mut app, "the tone is on", |s| {
        s["frequency_hz"] == 29.66e6
            && s["controls"]["tone"]["value"] == "On"
            && s["controls"]["tone_hz"]["value"] == "88.5 Hz"
            && s["controls"]["b"]["value"].to_string().contains("29.56")
    });
    assert_eq!(app.look(|s| s.receiver().unwrap().frequency), 14.195e6);
    // Saved from there it has all of it.
    let new = app.call(
        "memory",
        json!({"action": "add", "transceiver": true, "all_from_now": true}),
    );
    assert_eq!(
        (&new["frequency_hz"], &new["tone"]),
        (&json!(29.66e6), &json!("88.5"))
    );
    // The tone goes with the memory that brought it.
    let first = app.look(|s| {
        s.memories
            .iter()
            .find(|m| m.name == "DX")
            .unwrap()
            .id
            .clone()
    });
    let _ = app.try_call(
        "memory",
        json!({"action": "tune", "id": first, "transceiver": true}),
    );
    until(&mut app, "the tone is off", |s| {
        s["controls"]["tone"]["value"] == "Off"
    });
}

#[gpui::test]
fn quick_marks_with_keys(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    for hz in [7.05e6, 14.1e6, 14.2e6] {
        app.call("receiver", json!({"frequency_hz": hz}));
        app.cx.simulate_keystrokes("ctrl-f7");
    }
    assert_eq!(marks(&mut app), [7.05e6, 14.1e6, 14.2e6]);
    // The same place again is no second one.
    app.cx.simulate_keystrokes("ctrl-f7");
    assert_eq!(marks(&mut app).len(), 3);
    let at = |app: &mut Running| app.look(|s| s.receiver().unwrap().frequency);
    app.cx.simulate_keystrokes("ctrl-f5");
    assert_eq!(at(&mut app), 7.05e6);
    app.cx.simulate_keystrokes("ctrl-f5");
    assert_eq!(at(&mut app), 14.1e6);
    app.cx.simulate_keystrokes("ctrl-f6 ctrl-f6");
    assert_eq!(at(&mut app), 14.2e6);
    app.look(|s| s.save());
    let mut app = app.start_again(cx);
    assert_eq!(marks(&mut app).len(), 3);
    app.call("memory", json!({"action": "delete_mark", "number": 2}));
    assert_eq!(marks(&mut app), [7.05e6, 14.2e6]);
    assert!(
        app.try_call("memory", json!({"action": "delete_mark", "number": 3}))
            .is_err()
    );
    app.call("memory", json!({"action": "clear_marks"}));
    assert!(
        app.try_call("memory", json!({"action": "next_mark"}))
            .is_err()
    );
}

#[gpui::test]
fn names_stand_on_the_spectrum(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    for (i, hz) in [145.50e6, 145.505e6, 145.51e6, 145.6e6]
        .into_iter()
        .enumerate()
    {
        add(&mut app, &format!("Memory {i}"), hz, "Other");
    }
    app.call("receiver", json!({"frequency_hz": 145.55e6, "mode": "NFM"}));
    app.call("memory", json!({"action": "mark"}));
    for size in ["Small", "Normal", "Large"] {
        app.call("set", json!({"values": {SIZE: size}}));
        app.wait(0.5);
        let places = app.look(|s| s.current().unwrap().scope.borrow().mark_places());
        assert!(places.len() >= 5, "{size}: {places:?}");
        for (i, a) in places.iter().enumerate() {
            for b in &places[i + 1..] {
                let apart =
                    a.0 + a.2 <= b.0 || b.0 + b.2 <= a.0 || a.1 + a.3 <= b.1 || b.1 + b.3 <= a.1;
                assert!(apart, "{size}: {a:?} and {b:?}");
            }
        }
    }
    // A click goes there.
    let place = app.look(|s| {
        let id = s
            .memories
            .iter()
            .find(|m| m.name == "Memory 3")
            .unwrap()
            .id
            .clone();
        let scope = s.current().unwrap().scope.borrow();
        let all = (0..1440)
            .step_by(3)
            .flat_map(|x| (0..900).step_by(5).map(move |y| (x, y)));
        let mut all = all.map(|(x, y)| point(px(x as f32), px(y as f32)));
        all.find(|p| scope.mark_at(*p).as_deref() == Some(id.as_str()))
            .unwrap()
    });
    app.cx.simulate_click(place, Modifiers::default());
    app.wait(0.2);
    assert_eq!(app.look(|s| s.receiver().unwrap().frequency), 145.6e6);
    app.call("set", json!({"values": {ON_SCOPE: false}}));
    app.wait(0.5);
    assert!(app.look(|s| s.scope_marks(145.5e6, 1e6)).is_empty());
}
