// SPDX-License-Identifier: MPL-2.0

//! Orbits from own files and addresses, their age, and what is done with old ones.

use super::*;
use crate::orbit::SATELLITES;
use crate::records::Ask;
use crate::sat::shelf;
use crate::sat::sources::{ADDRESSES, CELESTRAK, NEW, OLDER, PAGE, READY, SATNOGS};
use crate::tablet::Sheet;

/// A table with one satellite whose elements were made so many days ago.
fn table(name: &str, number: u64, days: f64) -> String {
    let time = now() - days * 86_400.0;
    let epoch = format!("{}T{}", date_at(time), crate::station::clock_at(time));
    format!(
        "OBJECT_NAME,OBJECT_ID,EPOCH,MEAN_MOTION,ECCENTRICITY,INCLINATION,RA_OF_ASC_NODE,ARG_OF_PERICENTER,\
         MEAN_ANOMALY,NORAD_CAT_ID,BSTAR,MEAN_MOTION_DOT,MEAN_MOTION_DDOT\n\
         {name},,{epoch},14.2,.0012,98.1,84.3,158.3,201.7,{number},.1E-4,.1E-6,0\n"
    )
}

impl Running {
    /// Waits for threads, which take real time.
    fn orbits_until(&mut self, what: &str, done: impl Fn(&mut Station) -> bool) {
        for _ in 0..200 {
            self.wait(0.05);
            if self.look(&done) {
                return;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        let state = self.call("orbits", json!({}));
        panic!("{what} did not happen: {state}");
    }

    fn orbits_read(&mut self) {
        self.wait(0.1);
        self.orbits_until("reading", |s| s.sky.ready && !s.is_reading_orbits());
    }
}

fn index(number: u64) -> usize {
    let mut all = SATELLITES.iter();
    all.position(|s| s.number == number).expect("it is known")
}

#[gpui::test]
fn a_file_makes_a_satellite_known(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.fill();
    app.orbits_read();
    let file = app.home.join("mine.CSV");
    std::fs::write(&file, table("MYSAT", 123_456, 1.0)).unwrap();
    let state = app.call("orbits", json!({"action": "add_file", "path": file}));
    let done = state["done"].as_str().unwrap();
    assert_eq!(done, "1 satellite read. New ones are under All satellites");
    app.orbits_read();
    let state = app.call("orbits", json!({}));
    assert_eq!(state["files"][0]["name"], "mine.csv", "{state}");
    let twice = json!({"action": "add_file", "path": file});
    assert!(app.try_call("orbits", twice).is_err());

    let found = app.call("satellite", json!({"find": "mysat"}));
    assert_eq!(found["satellites"][0]["number"], 123_456, "{found}");
    // It is followed, has passes like all others, and stays as a favorite.
    app.call("satellite", json!({"open": 123_456}));
    app.look(|s| {
        assert_eq!(s.tracked, index(123_456));
        assert_eq!(s.orbit_source(s.tracked), "mine.csv");
        assert_eq!(s.orbit_age_words(s.tracked), "24 hours");
        assert!(s.sky.at(s.tracked, now()).is_some());
        s.star(s.tracked);
        assert!(s.has_satellite(s.tracked));
    });
    let elements = app.call("orbits", json!({"action": "elements"}));
    assert_eq!(elements["inclination_deg"], 98.1, "{elements}");
    assert!(elements["lines"].as_str().unwrap().contains("MYSAT,"));
    // It is there again after a new start, without any internet.
    let mut second = TestAppContext::single();
    app.look(|s| s.save());
    let mut app = app.start_again(&mut second);
    app.orbits_read();
    app.look(|s| {
        let i = index(123_456);
        assert!(s.has_satellite(i) && s.sky.orbit(i).is_some());
    });
}

#[gpui::test]
fn pasted_lines_and_folders_are_read(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.orbits_read();
    let iss = index(25_544);
    assert_eq!(app.look(|s| s.orbit_source(iss)), "SatNOGS");
    // Older elements change nothing, newer ones count.
    for (days, source) in [(40.0, "SatNOGS"), (-0.5, "Pasted")] {
        let text = table("ISS again", 25_544, days);
        app.cx
            .write_to_clipboard(gpui::ClipboardItem::new_string(text));
        app.look(|s| s.file_wish = Some(crate::records::FileWish::OrbitText));
        app.wait(0.1);
        app.orbits_read();
        let now = app.look(|s| s.orbit_source(iss));
        assert!(now.starts_with(source), "{now}");
    }
    assert_eq!(app.look(|s| s.sat.sources.parts.len()), 2);
    app.cx
        .write_to_clipboard(gpui::ClipboardItem::new_string("Hello".into()));
    app.look(|s| s.file_wish = Some(crate::records::FileWish::OrbitText));
    app.wait(0.1);
    let message = app.look(|s| s.notice.clone().unwrap().0);
    assert!(message.starts_with("There are no orbital elements"));

    // Another folder has other files.
    let folder = app.home.join("others");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("a.tle"), "nothing").unwrap();
    std::fs::write(folder.join("b.txt"), table("B", 700_001, 0.0)).unwrap();
    app.call("orbits", json!({"action": "folder", "path": folder}));
    app.orbits_read();
    let state = app.call("orbits", json!({}));
    let files = state["files"].as_array().unwrap();
    assert_eq!(files.len(), 2);
    assert!(files[0]["problem"].is_string() && files[1]["satellites"] == 1);
    assert_eq!(app.look(|s| s.orbit_source(iss)), "SatNOGS");
    // A file that comes later is seen after Reload.
    std::fs::write(folder.join("c.txt"), table("C", 700_002, 0.0)).unwrap();
    app.call("orbits", json!({"action": "reload"}));
    app.orbits_read();
    assert!(app.look(|_| shelf::listed(700_002).is_some()));
    app.look(|s| s.ask(Ask::DeleteOrbitFile(folder.join("c.txt"))));
    let station = app.station.clone();
    app.cx
        .update(|_, cx| station.update(cx, |s, cx| s.answer_yes(cx)));
    app.orbits_read();
    assert!(!folder.join("c.txt").exists());
    assert!(app.look(|_| shelf::listed(700_002).is_none()));
    let wrong = json!({"action": "folder", "path": folder.join("no")});
    assert!(app.try_call("orbits", wrong).is_err());
}

#[gpui::test]
fn own_addresses_are_loaded(cx: &mut TestAppContext) {
    let first: &'static str = table("WEB-1", 800_001, 0.2).leak();
    let mut app = Running::start(cx, Device::Computer);
    let off = json!({CELESTRAK: false, SATNOGS: false});
    app.call("set", json!({"values": off}));
    app.orbits_read();
    let (web, asked) = web(vec![("200 OK", first), ("500 Oh no", "")]);
    let address = format!("{web}/one.txt");
    // Typed in the field on the page.
    app.call("show", json!({"window": "settings", "page": PAGE}));
    app.look(|s| {
        s.texts.insert(NEW, address.clone());
        s.add_typed_orbit_address();
        assert_eq!(s.text(NEW), "");
    });
    app.orbits_until("the download", |s| s.sky.loads == 1);
    app.orbits_read();
    let state = app.call("orbits", json!({}));
    let it = &state["addresses"][0];
    assert_eq!(
        (&it["satellites"], &it["problem"]),
        (&json!(1), &Value::Null),
        "{state}"
    );
    assert!(it["loaded"].is_string());
    let found = app.call("satellite", json!({"find": "800001"}));
    assert_eq!(found["satellites"][0]["name"], "WEB-1", "{found}");
    // Not again within two hours.
    app.look(|s| s.update_orbits());
    assert!(!app.look(|s| s.sky.is_loading()));

    // Another file on the same computer fails, and its problem is shown.
    let second = format!("{web}/two.txt");
    app.call(
        "orbits",
        json!({"action": "add_address", "address": second}),
    );
    app.orbits_until("the second download", |s| s.sky.loads == 2);
    let state = app.call("orbits", json!({}));
    assert!(state["addresses"][1]["problem"].is_string(), "{state}");
    assert_eq!(asked.join().unwrap().len(), 2);
    app.look(|s| {
        assert_eq!(s.source_problems().len(), 1);
        // That computer is left alone now.
        s.update_orbits();
        assert!(!s.sky.is_loading());
    });

    // One that is not used has no satellites here, and what is changed takes its place.
    app.call(
        "orbits",
        json!({"action": "use_address", "address": address, "on": false}),
    );
    app.orbits_read();
    assert!(app.look(|_| shelf::listed(800_001).is_none()));
    app.call(
        "orbits",
        json!({"action": "use_address", "address": address, "on": true}),
    );
    app.orbits_read();
    assert!(app.look(|_| shelf::listed(800_001).is_some()));
    let third = "http://127.0.0.1:1/three.txt";
    let change = json!({"action": "add_address", "address": third, "instead": second});
    app.call("orbits", change);
    let text = app.look(|s| s.text(ADDRESSES).to_string());
    assert_eq!(text, format!("{address} {third}"));
    for wrong in [third, "nonsense"] {
        let add = json!({"action": "add_address", "address": wrong});
        assert!(app.try_call("orbits", add).is_err(), "{wrong}");
    }
    app.call(
        "orbits",
        json!({"action": "add_address", "address": "celestrak, weather"}),
    );
    app.call(
        "orbits",
        json!({"action": "remove_address", "address": third}),
    );
    let all = app.look(|s| s.orbit_addresses());
    assert_eq!((all.len(), all[1].address.as_str()), (2, READY[2].1));
}

#[gpui::test]
fn old_satellites_can_go(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.orbits_read();
    let (old, fresh, gone) = (27_607, 44_909, 24_278);
    for (number, days) in [(old, 45.0), (fresh, 1.0), (gone, 1.0)] {
        app.call(
            "orbits",
            json!({"action": "add_text", "text": table("X", number, days)}),
        );
    }
    app.orbits_read();
    let names = |s: &mut Station| -> Vec<u64> {
        let all = s.old_satellites().into_iter();
        let all = all.map(|o| SATELLITES[o.0].number);
        // The test data of QO-100 grows older every day.
        all.filter(|n| *n != 43_700).collect()
    };
    app.look(|s| {
        assert_eq!(names(s), [old]);
        assert!(s.has_old_orbit(index(old)) && !s.has_old_orbit(index(fresh)));
        let warning = s.orbit_warning(index(old)).unwrap();
        assert!(warning.contains("45 days"), "{warning}");
        assert!(s.old_orbits().contains(&index(old)));
        s.catalog.gone.insert(gone);
        assert_eq!(names(s), [old, gone]);
    });
    app.call("set", json!({"values": {OLDER: "60 days"}}));
    app.look(|s| {
        assert_eq!(names(s), [gone]);
        s.ask_remove_old();
        let (question, yes) = s.question_text();
        assert!(question.contains("FO-29") && yes == "Remove", "{question}");
    });
    let station = app.station.clone();
    app.cx
        .update(|_, cx| station.update(cx, |s, cx| s.answer_yes(cx)));
    app.wait(0.1);
    app.look(|s| {
        assert!(!s.has_satellite(index(gone)) && s.has_satellite(index(old)));
        assert!(names(s).is_empty());
    });
    // Another program can only remove what is old.
    app.call("set", json!({"values": {OLDER: "30 days"}}));
    let remove = |name: &str| json!({"action": "remove_old", "satellites": name});
    assert!(app.try_call("orbits", remove("RS-44")).is_err());
    app.call("orbits", remove("SO-50"));
    assert!(app.look(|s| !s.has_satellite(index(old))));
}

#[gpui::test]
fn the_sheet_and_the_page_show_everything(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = Running::start(cx, device);
        app.fill();
        app.orbits_read();
        app.call(
            "orbits",
            json!({"action": "add_text", "text": table("ISS", 25_544, 20.0)}),
        );
        std::fs::remove_file(config::folder().unwrap().join("orbits/25544.csv")).unwrap();
        app.call(
            "orbits",
            json!({"action": "add_address", "address": "http://127.0.0.1:1/x"}),
        );
        app.orbits_until("the download", |s| s.sky.loads > 0);
        app.orbits_read();
        app.call("show", json!({"window": "settings", "page": PAGE}));
        app.listen();
        let says = |app: &mut Running, text: &str| {
            let all = app.heard();
            let there = |n: &Node| n.name.contains(text) || n.value.contains(text);
            assert!(all.iter().any(there), "{device:?}: {text}: {all:#?}");
        };
        for text in [
            "Add file",
            "Paste",
            "Reload",
            "Update now",
            "Load again",
            "The last try failed",
            "Change, 127.0.0.1:1",
        ] {
            says(&mut app, text);
        }
        app.press(37, |s| s.open_sources());
        if matches!(device, Device::Iphone | Device::IphoneOnItsSide) {
            continue;
        }
        app.call("show", json!({"screen": "Satellites", "window": "none"}));
        app.look(|s| {
            s.follow(index(25_544));
            s.sat.sources.elements = true;
            s.tablet.sheet = Some(Sheet::Orbits);
        });
        app.wait(0.1);
        for text in [
            "Orbital elements",
            "Ascending node",
            "The orbit data is 20 days old",
            "Remove old satellites",
        ] {
            says(&mut app, text);
        }
        app.look(|s| s.copy_elements(index(25_544)));
        app.wait(0.1);
        let copied = app.cx.read_from_clipboard().and_then(|c| c.text());
        assert!(copied.unwrap().contains("ISS,"));
    }
}

#[gpui::test]
fn an_address_waits_for_another_download(cx: &mut TestAppContext) {
    let first: &'static str = table("WEB-1", 800_001, 0.2).leak();
    let mut app = Running::start(cx, Device::Iphone);
    app.call("set", json!({"values": {CELESTRAK: false, SATNOGS: false}}));
    app.orbits_read();
    let (one, _) = web(vec![("200 OK", first)]);
    let (two, _) = web(vec![("200 OK", first)]);
    for address in [one, two] {
        app.call(
            "orbits",
            json!({"action": "add_address", "address": format!("{address}/x")}),
        );
    }
    app.orbits_until("both downloads", |s| {
        s.sky.log.sources.values().filter(|f| f.count == 1).count() == 2
    });
}
