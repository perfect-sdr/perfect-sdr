// SPDX-License-Identifier: MPL-2.0

//! The tables and charts of the satellites in the whole app.

use std::time::{Duration, Instant};

use gpui::TestAppContext;
use serde_json::{Value, json};

use super::{Device, Running};
use crate::orbit::Pass;
use crate::sat::View;
use crate::sat::tables::{SPAN, Way};
use crate::station::{Screen, Slider, now};
use crate::words::tests;

impl Running {
    /// Opens the app at a place with passes, and one of the views.
    fn with_sky(cx: &mut TestAppContext, device: Device, view: View) -> Self {
        let mut app = Self::start(cx, device);
        app.call("set", json!({"values": {"Grid locator": "JO40"}}));
        app.wait(1.5);
        app.view(view);
        app
    }

    fn view(&mut self, view: View) {
        self.look(|s| s.show_sat(view));
        self.wait(0.1);
        self.calculated();
    }

    /// Waits for the threads that calculate.
    #[track_caller]
    fn calculated(&mut self) {
        let limit = Instant::now() + Duration::from_secs(120);
        loop {
            self.wait(0.1);
            let busy = self.look(|s| {
                let tables = &mut s.sat.tables;
                tables.next.follow();
                tables.all.follow();
                tables.next.is_busy() || tables.all.is_busy()
            });
            if !busy {
                return;
            }
            assert!(Instant::now() < limit);
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn set_one(&mut self, name: &str, value: Value) {
        self.call("set", json!({"values": {name: value}}));
        self.wait(0.1);
        self.calculated();
    }
}

#[gpui::test]
fn says_where_all_satellites_are_now(cx: &mut TestAppContext) {
    let mut app = Running::with_sky(cx, Device::Computer, View::Now);
    let answer = app.call("passes", json!({"table": "now"}));
    let all = answer["satellites"].as_array().unwrap().clone();
    let of = |name: &str| all.iter().find(|s| s["satellite"] == name).unwrap().clone();
    let (iss, qo100) = (of("ISS"), of("QO-100"));
    // QO-100 stands still in the south, a bit to the east.
    assert_eq!(qo100["in_view"], true);
    assert_eq!(qo100["stands_still"], true);
    assert!(
        (qo100["longitude"].as_f64().unwrap() - 25.9).abs() < 0.5,
        "{qo100}"
    );
    assert_eq!(qo100["sets_in_s"], Value::Null);
    assert!(["North", "South"].contains(&iss["direction"].as_str().unwrap()));
    assert!(
        (380..450).contains(&(iss["height_km"].as_f64().unwrap() as i32)),
        "{iss}"
    );
    let speed = iss["range_rate_km_s"].as_f64().unwrap();
    let doppler = iss["doppler_khz"].as_f64().unwrap();
    // A satellite that comes closer is heard higher.
    assert!(speed.abs() < 8.0 && (speed * doppler <= 0.0), "{iss}");
    assert!(
        (doppler + speed / 299_792.458 * 145.8e3).abs() < 0.05,
        "{iss}"
    );
    assert!(iss["sets_in_s"].as_f64().unwrap() > 0.0);

    // Only those in view, and those that rise soon.
    app.set_one("In the sky now shows", json!("In view now"));
    assert!(app.look(|s| s.sky_rows().iter().all(|h| h.is_up())));
    let names = |app: &mut Running| {
        app.look(|s| {
            let rows = s.sky_rows().into_iter();
            rows.map(|h| crate::orbit::SATELLITES[h.satellite].name)
                .collect::<Vec<_>>()
        })
    };
    let all = app.look(|s| s.sky_rows());
    assert!(all.iter().any(|h| h.fixed == Some(true)));
    app.set_one("In the sky now shows", json!("All satellites"));
    let rises = app
        .look(|s| s.sky_rows().iter().find_map(|h| h.pass))
        .unwrap()
        .rise;
    app.look(|s| s.set_option("In the sky now shows", "Within 60 min"));
    let soon = names(&mut app).contains(&"ISS");
    assert_eq!(soon, rises < now() + 3600.0);

    // Sorted by a column, the other way around, and as before.
    app.set_one("In the sky now shows", json!("All satellites"));
    let before = names(&mut app);
    let distances = |app: &mut Running| -> Vec<f64> {
        app.look(|s| {
            let rows = s.sky_rows();
            rows.iter().filter_map(|h| Some(h.seen?.distance)).collect()
        })
    };
    app.look(|s| s.sort_sky(9));
    assert!(distances(&mut app).is_sorted());
    app.look(|s| s.sort_sky(9));
    assert!(distances(&mut app).iter().rev().is_sorted());
    app.look(|s| s.sort_sky(9));
    assert_eq!(names(&mut app), before);

    // A click on a line follows the satellite. How high the head is depends on the letters.
    let mut follows = |y: usize| {
        app.call("input", json!({"action": "click", "x": 700, "y": y}));
        app.look(|s| crate::orbit::SATELLITES[s.tracked].name)
    };
    let row = before.iter().position(|n| *n == "QO-100").unwrap();
    // From below, because a click on the head sorts.
    let first = (150..230).rev().step_by(10).map(|y| y + 30 * row);
    let found = first.into_iter().find(|y| follows(*y) == "QO-100");
    let next = found.unwrap() + 30;
    assert_eq!(follows(next), before[row + 1]);
}

#[gpui::test]
fn lists_a_thousand_passes(cx: &mut TestAppContext) {
    let mut app = Running::with_sky(cx, Device::Computer, View::Passes);
    let passes = app.look(|s| s.next_passes());
    assert_eq!(passes.len(), 50);
    assert!(passes.is_sorted_by(|a, b| a.set < b.rise));
    app.set_one("Lowest pass", json!("20°"));
    app.set_one("Number of passes", json!("1000"));
    let passes = app.look(|s| s.next_passes());
    assert!(passes.len() > 500 && passes.iter().all(|p| p.highest >= 20.0));
    // Nobody can say when these are.
    let last = *passes.last().unwrap();
    assert!(app.look(|s| s.is_doubtful(0, last.rise) && !s.is_doubtful(0, passes[0].rise)));
    let doubt = app.look(|s| s.doubt(&passes)).unwrap();
    assert!(doubt.contains("more than two weeks"), "{doubt}");

    // One that is weeks away is chosen, shown and recorded like the others.
    let far = passes[100];
    app.look(|s| s.choose_sat_pass(&far));
    app.wait(0.6);
    let shown = app.look(|s| s.pass_in_view()).unwrap();
    assert!(shown.is_same(&far) && !app.look(|s| s.will_record(&far)));
    app.look(|s| s.toggle_pass(shown.number));
    assert!(app.look(|s| s.will_record(&far)));
    app.look(|s| s.step_pass(1));
    assert!(
        app.look(|s| s.pass_in_view())
            .unwrap()
            .is_same(&passes[101])
    );
    app.look(|s| s.step_pass(-1));
    app.look(|s| s.step_pass(-1));
    assert!(app.look(|s| s.pass_in_view()).unwrap().is_same(&passes[99]));

    let answer = app.call(
        "passes",
        json!({"satellite": "ISS", "count": 5, "lowest_degrees": 10}),
    );
    assert_eq!(answer["complete"], true);
    let some = answer["passes"].as_array().unwrap();
    assert_eq!(some.len(), 5);
    for pass in some {
        assert!(pass["highest_degrees"].as_f64().unwrap() >= 10.0);
        assert!(pass["rises_utc"].as_str() < pass["highest_utc"].as_str());
        assert!(pass["highest_utc"].as_str() < pass["sets_utc"].as_str());
        assert!((0.0..=360.0).contains(&pass["azimuth_highest"].as_f64().unwrap()));
        assert_eq!(pass["doubtful"], false);
    }
}

#[gpui::test]
fn the_chart_and_the_map_show_the_same_moment(cx: &mut TestAppContext) {
    let mut app = Running::with_sky(cx, Device::Computer, View::Passes);
    let pass = app.look(|s| s.next_passes()[1]);
    app.look(|s| s.choose_sat_pass(&pass));
    app.wait(0.1);
    // The curve is between the scales, from 468 + 9 to 1371.
    let click = json!({"action": "click", "x": 924, "y": 260});
    app.call("input", click);
    let part = app.look(|s| s.value(Slider::PassTime));
    assert!((part - 50.0).abs() < 1.5, "{part}");
    let (shown, moment) = app.look(|s| s.moment());
    assert!(shown.unwrap().is_same(&pass));
    let middle = (pass.rise + pass.set) / 2.0;
    assert!((moment - middle).abs() < 10.0);
    let drag = json!({"action": "drag", "x": 924, "y": 260, "to_x": 1435, "to_y": 260});
    app.call("input", drag);
    // To the right of the curve it stays at its end.
    assert!(app.look(|s| s.value(Slider::PassTime)) > 99.0);
    assert!(!app.look(|s| s.sat.tables.holds));

    let course = app.call("passes", json!({"table": "pass"}));
    let points = course["course"].as_array().unwrap();
    assert!(points.len() > 30, "{course}");
    let up = |p: &Value| p["elevation"].as_f64().unwrap();
    let most = points.iter().map(up).fold(0.0, f64::max);
    assert!((most - pass.highest).abs() < 1.5, "{most} {}", pass.highest);
    assert!(up(&points[0]) < 1.0);

    // Swapped, and with the other curves.
    for curve in ["Height", "Distance", "None", "Azimuth"] {
        for swap in [true, false] {
            let values = json!({"Second curve": curve, "Swap elevation and azimuth": swap});
            app.call("set", json!({"values": values}));
            let chart = app.look(|s| s.chart_of(&s.curve(&pass)));
            let names = (chart.main.name(), chart.second.map(|l| l.name()));
            let wanted = match (curve, swap) {
                ("None", _) => None,
                ("Azimuth", true) => Some("Elevation".to_string()),
                ("Azimuth", _) => Some("Azimuth".into()),
                _ => Some(format!("{curve}, km")),
            };
            let large = if swap { "Azimuth" } else { "Elevation" };
            assert_eq!(names, (large.to_string(), wanted));
        }
    }

    // Below the map it is there while it is wanted, and its map is smaller then.
    app.view(View::Map);
    app.listen();
    let sliders = |app: &mut Running| {
        let mut all = app.heard();
        all.retain(|n| n.name == "Moment in the pass");
        all
    };
    let chart = sliders(&mut app);
    assert_eq!(chart.len(), 1, "{chart:?}");
    assert!(chart[0].value.contains("Elevation"), "{chart:?}");
    app.set_one("Pass chart", json!(false));
    let slider = sliders(&mut app);
    assert_eq!(slider.len(), 1);
    assert!(slider[0].value.contains('%'), "{slider:?}");
}

#[gpui::test]
fn the_schedule_has_a_line_for_each_satellite(cx: &mut TestAppContext) {
    let mut app = Running::with_sky(cx, Device::Computer, View::Schedule);
    app.set_one(SPAN, json!("96 h"));
    let passes = app.look(|s| s.schedule_passes());
    let last = passes.last().unwrap();
    assert!(passes.len() > 15 && last.rise > now() + 70.0 * 3600.0);
    app.set_one(SPAN, json!("24 h"));
    let passes = app.look(|s| s.schedule_passes());
    let iss: Vec<Pass> = passes
        .iter()
        .filter(|p| p.satellite == 0)
        .copied()
        .collect();
    assert!(iss.len() > 2);

    // The bars are between 554 and 1426 across; the first line is that of the ISS.
    let place = |p: &Pass| {
        let whole = 24.0 * 3600.0;
        let start = now() - whole * 0.02;
        554.0 + ((p.rise + p.set) / 2.0 - start) / whole * 872.0
    };
    let pass = iss[1];
    let line = app
        .look(|s| s.satellites_wanted().iter().position(|i| *i == 0))
        .unwrap();
    // How high the head is depends on the letters.
    let is_on_it = |y: &usize| {
        app.call(
            "input",
            json!({"action": "move", "x": place(&pass), "y": *y}),
        );
        app.look(|s| s.sat.tables.over)
            .is_some_and(|p| p.is_same(&pass))
    };
    let y = (180..280).step_by(10).map(|y| y + 30 * line).find(is_on_it);
    let y = y.unwrap();
    app.call(
        "input",
        json!({"action": "click", "x": place(&pass), "y": y}),
    );
    assert!(app.look(|s| s.pass_in_view()).unwrap().is_same(&pass));
    app.call("input", json!({"action": "move", "x": 300, "y": 870}));
    assert!(app.look(|s| s.sat.tables.over).is_none());

    let answer = app.call("passes", json!({"table": "schedule", "hours": 24}));
    assert_eq!(answer["found"].as_u64().unwrap() as usize, passes.len());

    // The list at the left reaches as far as wanted.
    app.set_one("Hours ahead", json!("96 h"));
    let limit = Instant::now() + Duration::from_secs(60);
    while !app.look(|s| {
        s.passes_shown()
            .iter()
            .any(|p| p.rise > now() + 70.0 * 3600.0)
    }) {
        assert!(Instant::now() < limit);
        std::thread::sleep(Duration::from_millis(10));
        app.wait(0.6);
    }
}

#[gpui::test]
fn tables_can_be_taken_along(cx: &mut TestAppContext) {
    let mut app = Running::with_sky(cx, Device::Computer, View::Passes);
    let csv = app.call("passes", json!({"count": 7, "format": "csv"}));
    let csv = csv["csv"].as_str().unwrap();
    let mut lines = csv.lines();
    assert_eq!(
        lines.next(),
        Some(
            "Date,Rise (UTC),Azimuth at rise (degrees),Highest elevation (degrees),Time of highest (UTC),\
             Azimuth at highest (degrees),Set (UTC),Azimuth at set (degrees),Length,Recorded,Alarm"
        )
    );
    assert_eq!(lines.clone().count(), 7);
    assert!(
        lines.all(|l| l.split(',').count() == 11 && !l.contains('°')),
        "{csv}"
    );

    let text = app.call("passes", json!({"count": 7, "format": "text"}));
    let text = text["text"].as_str().unwrap();
    assert!(
        text.starts_with("Next passes of ISS\nSeen from JO40"),
        "{text}"
    );
    let lines: Vec<&str> = text.lines().skip_while(|l| !l.is_empty()).skip(1).collect();
    assert_eq!(lines.len(), 8);
    // The columns are below each other.
    let date = lines[0].find("Date").unwrap();
    assert!(
        lines[1..].iter().all(|l| l[date..].starts_with("20")),
        "{text}"
    );

    let ics = app.call("passes", json!({"count": 7, "format": "calendar"}));
    let ics = ics["calendar"].as_str().unwrap();
    assert_eq!(ics.matches("BEGIN:VEVENT\r\n").count(), 7);
    assert!(ics.lines().all(|l| l.len() <= 75), "{ics}");
    assert!(ics.contains("SUMMARY:ISS\\, up to "));
    let field = |name: &str| {
        let line = ics.lines().find(|l| l.starts_with(name)).unwrap();
        line[name.len()..].to_string()
    };
    assert!(field("DTSTART:") < field("DTEND:") && field("DTSTART:").ends_with('Z'));

    // The buttons: into the clipboard, into a file that the person chooses, and to the printer.
    app.look(|s| s.take_along(Way::Copy));
    app.wait(0.2);
    let copied = app.cx.read_from_clipboard().and_then(|c| c.text()).unwrap();
    assert!(copied.starts_with("Next passes of ISS\n"), "{copied}");
    assert_eq!(copied.lines().filter(|l| l.contains("  20")).count(), 50);
    let folder = super::home();
    for (way, name) in [
        (Way::Text, "a.txt"),
        (Way::Csv, "a.csv"),
        (Way::Calendar, "a.ics"),
    ] {
        app.look(|s| s.take_along(way));
        app.wait(0.1);
        let path = folder.join(name);
        app.cx.simulate_new_path_selection(|_| Some(path.clone()));
        app.wait(0.1);
        assert!(std::fs::read(&path).unwrap().len() > 500);
    }
    // With a printer chosen, for which a test has none, nothing is opened.
    app.look(|s| s.texts.insert(crate::log_tools::PRINTER, "Office".into()));
    for view in [View::Passes, View::Schedule, View::Now, View::Map] {
        app.view(view);
        let way = if view == View::Map {
            Way::PrintMap
        } else {
            Way::Print
        };
        app.look(|s| s.take_along(way));
        app.wait(0.1);
        let told = app
            .look(|s| s.notice.as_ref().map(|n| n.0.clone()))
            .unwrap();
        assert!(told.ends_with("It is with the printer"), "{told}");
        let path = told.strip_prefix("Saved in ").unwrap();
        let path = path.strip_suffix(". It is with the printer").unwrap();
        let file = std::fs::read(path).unwrap();
        assert!(file.starts_with(b"%PDF"));
        if let Some(folder) = std::env::var_os("PERFECT_SDR_PAPER") {
            let name = format!("{view:?}.pdf");
            std::fs::write(std::path::Path::new(&folder).join(name), file).unwrap();
        }
    }
}

/// The time of the device and miles, wherever a pass is shown.
#[gpui::test]
fn every_view_has_the_units_that_were_chosen(cx: &mut TestAppContext) {
    for device in [Device::Computer, Device::Ipad, Device::Iphone] {
        let mut app = Running::with_sky(cx, device, View::Map);
        let values = json!({"Satellite times": "Local time", "Distances": "Miles"});
        app.call("set", json!({"values": values}));
        app.listen();
        for view in [View::Map, View::Now, View::Passes, View::Schedule] {
            app.view(view);
            let wrong = wrong_units(&mut app);
            assert!(wrong.is_empty(), "{device:?}, {view:?}: {wrong:?}");
        }
        if device == Device::Iphone {
            let pages: [fn(&mut crate::station::Station); 2] =
                [|s| s.show(Screen::Satellites), |s| s.open_satellite(0)];
            for page in pages {
                app.look(page);
                app.wait(0.1);
                let wrong = wrong_units(&mut app);
                assert!(wrong.is_empty(), "{wrong:?}");
            }
        }
    }
}

fn wrong_units(app: &mut Running) -> Vec<String> {
    let texts = app.heard().into_iter().flat_map(|n| [n.name, n.value]);
    // The clock in the menu belongs to the whole app.
    texts
        .filter(|t| t.contains(" km") || t.contains("UTC") && t.len() > 9)
        .collect()
}

/// Every word of these views is translated.
#[gpui::test]
fn the_views_speak_other_languages(cx: &mut TestAppContext) {
    let mut missed = std::collections::BTreeSet::new();
    for language in ["Deutsch", "Türkçe"] {
        for device in [Device::Computer, Device::IpadUpright, Device::Iphone] {
            let mut app = Running::with_sky(cx, device, View::Map);
            app.fill();
            let values = json!({"Language": language, "Show info buttons": true});
            app.call("set", json!({"values": values}));
            app.listen();
            app.look(|_| tests::missed());
            for curve in ["Height", "Distance"] {
                app.call("set", json!({"values": {"Second curve": curve}}));
                for view in [View::Map, View::Now, View::Passes, View::Schedule] {
                    app.view(view);
                    app.look(|s| {
                        let part = s.value(Slider::PassTime);
                        s.set_value(Slider::PassTime, part);
                        s.sheet_here().text();
                    });
                    app.wait(0.1);
                }
            }
            app.call("set", json!({"values": {"Number of passes": "500"}}));
            app.view(View::Passes);
            let texts = app.look(|s| s.sheet_here().text());
            assert!(!texts.contains("Azimuth"), "{texts}");
            app.look(|s| _ = s.pass_calendar(&s.next_passes()[..1]));
            let help: Vec<_> = app.look(|_| {
                let part = &crate::sat::tables::PART;
                let help = part.help.iter().flat_map(|h| [h.0, h.1]);
                let help = help.chain(part.functions.iter().map(|f| f.0));
                let entries = part.options.iter().filter_map(|o| (part.entries)(o.0));
                help.chain(entries.flatten()).collect()
            });
            app.look(|_| {
                for text in help {
                    crate::words::t(text);
                }
            });
            missed.extend(app.look(|_| tests::missed()));
        }
    }
    // Names of satellites, places and radios are the same everywhere.
    let word = |t: &String| {
        let mut words = t.split(|c: char| !c.is_alphabetic());
        words.any(|w| w.len() > 2 && w.chars().any(|c| c.is_ascii_lowercase()))
    };
    missed.retain(word);
    let same = [
        // Frequencies.
        "RX ",
        "Meteor-M2 4",
        "RTL-SDR",
        "Name",
        "Copy",
        "Details",
        "km/s",
        "Doppler",
        "Elevation",
        "Repeater",
        "Transponder",
        // Days of the week come in the language already.
        "Per",
        "Cum",
        "Cmt",
        "Paz",
        "Pzt",
        "Sal",
        "Çar",
    ];
    missed.retain(|t| !same.iter().any(|s| t.starts_with(s)));
    // The Doppler shift, which is only there while a satellite is up.
    missed.retain(|t| !(t.starts_with(['+', '\u{2212}']) && t.ends_with(" kHz")));
    assert!(missed.is_empty(), "{missed:#?}");
}

#[gpui::test]
fn the_views_fit_every_device(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = Running::with_sky(cx, device, View::Map);
        app.call("set", json!({"values": {"Show info buttons": true}}));
        for view in [View::Now, View::Passes, View::Schedule] {
            app.view(view);
            app.press(61, |s| s.show_sat(view));
            app.view(view);
        }
        assert!(app.look(|s| s.screen == Screen::Satellites));
    }
}
