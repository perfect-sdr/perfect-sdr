// SPDX-License-Identifier: MPL-2.0

//! Alarms, announcements and the data for other programs in the whole app.

use std::io::{BufRead, BufReader};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::time::{Duration, Instant};

use gpui::TestAppContext;
use serde_json::{Value, json};

use super::{Device, Running};
use crate::orbit::{Pass, SATELLITES};
use crate::sat::View;
use crate::station::{Dialog, Screen, now};

/// An app in which the ISS rises in ten minutes, and which stays on UTC and English.
fn started(cx: &mut TestAppContext, device: Device) -> Running {
    let mut app = Running::start(cx, device);
    // First, because a real pass can be minutes away, and its reminder would be right to ring.
    let values = json!({"Remind me before a pass": "Off", "Lowest pass": "0°"});
    app.call("set", json!({"values": values}));
    app.fill();
    app
}

fn alarms(app: &mut Running, arguments: Value) -> Value {
    app.call("satellite_alarms", arguments)
}

/// The next pass of the followed satellite.
fn next(app: &mut Running) -> Pass {
    app.look(|s| {
        let tracked = s.tracked;
        let mut passes = s.sky.passes(now());
        *passes.find(|p| p.satellite == tracked).unwrap()
    })
}

fn rung(app: &mut Running) -> Vec<(String, &'static str)> {
    app.look(|s| {
        let last = s.sat.alarms.last.iter();
        last.map(|r| (r.text.clone(), r.sound)).collect()
    })
}

#[gpui::test]
fn an_alarm_rings_at_each_of_its_times(cx: &mut TestAppContext) {
    let mut app = started(cx, Device::Computer);
    let pass = next(&mut app);
    let satellite = pass.satellite().name;
    let given = json!({
        "action": "set", "satellite": satellite, "minutes": "5, 2, 1", "sound": "two tones", "hours": "always",
    });
    let state = alarms(&mut app, given);
    assert_eq!(state["alarms"][0]["minutes"], json!([5, 2, 1]));
    assert_eq!(state["coming"][0]["pass"], pass.number);
    let at = |app: &mut Running, before: f64| app.look(|s| s.ring_alarms(pass.rise - before));
    at(&mut app, 301.0);
    assert!(rung(&mut app).is_empty());
    for before in [300.0, 299.0, 200.0, 119.0, 118.0, 59.0, 1.0] {
        at(&mut app, before);
    }
    let all = rung(&mut app);
    assert_eq!(all.len(), 3, "{all:?}");
    assert!(
        all[0]
            .0
            .starts_with(&format!("{satellite} rises in 5 min. From "))
    );
    assert_eq!(all[2].1, "Two tones");
    let news = app.look(|s| s.notice.clone().unwrap().0);
    assert!(news.contains("rises in 1 min"), "{news}");
}

#[gpui::test]
fn only_what_was_chosen_rings(cx: &mut TestAppContext) {
    let mut app = started(cx, Device::Computer);
    let pass = next(&mut app);
    let name = pass.satellite().name;
    // Started a minute before the rise, it rings once and not for every time that is over. All of them are later than now,
    // because the app itself looks at the clock too.
    let set = |app: &mut Running, more: Value| {
        let mut given = json!({"action": "set", "satellite": name, "minutes": "5, 2, 1"});
        let more = more.as_object().unwrap().clone();
        given.as_object_mut().unwrap().extend(more);
        alarms(app, given)
    };
    set(&mut app, json!({"lowest": 60}));
    app.look(|s| {
        let mut low = pass;
        low.highest = 59.0;
        assert_eq!(s.pass_alarm(&low), None);
        low.highest = 61.0;
        assert!(s.pass_alarm(&low).is_some());
    });
    set(&mut app, json!({"lowest": 0, "on": false}));
    app.look(|s| s.ring_alarms(pass.rise - 60.0));
    assert!(rung(&mut app).is_empty());
    set(&mut app, json!({"on": true}));
    app.look(|s| s.ring_alarms(pass.rise - 60.0));
    app.look(|s| s.ring_alarms(pass.rise - 59.0));
    assert_eq!(rung(&mut app).len(), 1);
    // Another satellite does not ring, unless its alarm is for whatever is followed.
    let state = alarms(&mut app, json!({"action": "remove", "satellite": name}));
    assert_eq!(state["coming"], json!([]));
    let followed = json!({"action": "set", "satellite": "followed", "minutes": 15});
    let state = alarms(&mut app, followed);
    let coming = state["coming"].as_array().unwrap();
    assert!(!coming.is_empty() && coming.iter().all(|c| c["satellite"] == name));
    for (wrong, words) in [
        (json!({"action": "set"}), "satellite is missing"),
        (
            json!({"action": "set", "satellite": "Q1ABC"}),
            "no satellite",
        ),
        (
            json!({"action": "set", "satellite": name, "minutes": "7"}),
            "7 is none",
        ),
        (
            json!({"action": "set", "satellite": name, "hours": "25-3"}),
            "hours",
        ),
        (
            json!({"action": "set", "satellite": name, "lowest": 12}),
            "lowest",
        ),
        (json!({"action": "pass", "pass": 99_999}), "no pass"),
        (json!({"action": "dance"}), "action must"),
    ] {
        let problem = app.try_call("satellite_alarms", wrong).unwrap_err();
        assert!(problem.contains(words), "{problem}");
    }
}

#[gpui::test]
fn a_bell_belongs_to_a_single_pass_and_stays(cx: &mut TestAppContext) {
    let mut app = started(cx, Device::Computer);
    let pass = next(&mut app);
    assert_eq!(app.look(|s| s.pass_alarm(&pass)), None);
    app.look(|s| s.toggle_pass_alarm(pass.number));
    let single = json!({"action": "set", "satellite": "single", "minutes": "5", "sound": "Chime"});
    let state = alarms(&mut app, single);
    assert_eq!(state["coming"].as_array().unwrap().len(), 1);
    assert_eq!(state["coming"][0]["sound"], "Chime");
    // It wins over the alarm of its satellite, both ways.
    let of_all = json!({"action": "set", "satellite": "followed", "minutes": "10"});
    alarms(&mut app, of_all);
    let off = json!({"action": "pass", "pass": pass.number, "on": false});
    let state = alarms(&mut app, off);
    let coming = state["coming"].as_array().unwrap();
    assert!(coming.iter().all(|c| c["pass"] != pass.number));
    app.look(|s| s.ring_alarms(pass.rise - 60.0));
    assert!(rung(&mut app).is_empty());
    // Also after a restart.
    app.wait(4.0);
    let mut app = app.start_again(cx);
    app.wait(1.5);
    app.look(|s| {
        assert_eq!(s.pass_alarm(&pass), None);
        assert_eq!(s.alarm_rules().len(), 2);
        assert_eq!(s.alarm_rules()[1].sound, "Chime");
    });
}

/// The option from before there was a list.
#[gpui::test]
fn the_old_reminder_still_works(cx: &mut TestAppContext) {
    let mut app = started(cx, Device::Computer);
    let values = json!({"Remind me before a pass": "5 min"});
    app.call("set", json!({"values": values}));
    let pass = next(&mut app);
    app.look(|s| s.ring_alarms(pass.rise - 290.0));
    app.look(|s| s.ring_alarms(pass.rise - 10.0));
    let all = rung(&mut app);
    assert_eq!((all.len(), all[0].1), (1, "No sound"));
    app.call("set", json!({"values": {"Lowest pass": "40°"}}));
    app.look(|s| {
        let mut low = pass;
        low.highest = 20.0;
        assert_eq!(s.pass_alarm(&low), None);
        s.set_pass_recorded(pass.number, true);
        assert!(s.pass_alarm(&pass).is_some());
    });
}

/// The passes at their real times, because the place of the satellite is said too.
fn on_time(app: &mut Running) -> Pass {
    app.call("set", json!({"values": {"Grid locator": "KN42"}}));
    app.wait(2.5);
    // The highest one of the day, or there would hardly be anything to say.
    app.look(|s| {
        let tracked = s.tracked;
        let passes = s.sky.passes(now()).filter(|p| p.satellite == tracked);
        *passes
            .max_by(|a, b| a.highest.total_cmp(&b.highest))
            .unwrap()
    })
}

/// Goes through a pass second by second and returns what was said.
fn listen_to(app: &mut Running, pass: &Pass) -> Vec<String> {
    app.look(|s| {
        s.sat.alarms.voice = Default::default();
        let mut time = pass.rise - 700.0;
        while time < pass.set + 30.0 {
            s.follow_voice(time);
            time += 1.0;
        }
        s.sat.alarms.voice.said.iter().cloned().collect()
    })
}

#[gpui::test]
fn announces_a_pass_from_the_beginning_to_the_end(cx: &mut TestAppContext) {
    let mut app = started(cx, Device::Computer);
    let mut pass = next(&mut app);
    let name = pass.satellite().name;
    assert!(listen_to(&mut app, &pass).is_empty(), "off at first");
    let values = json!({
        "Spoken announcements": true, "Announce the rise": "2 min", "Say where it is": "Off",
    });
    app.call("set", json!({"values": values}));
    pass = on_time(&mut app);
    let said = listen_to(&mut app, &pass);
    assert_eq!(said.len(), 5, "{said:?}");
    assert!(said[0].starts_with(&format!("{name} rises in 2 minutes, ")));
    assert!(said[1].starts_with(&format!("{name} is above the horizon, ")));
    let height = format!(
        "{name} is at its highest point, {:.0} degrees, ",
        pass.highest
    );
    assert!(said[2].starts_with(&height), "{said:?}");
    assert!(said[3].starts_with(&format!("{name} sets in 1 minute, ")));
    assert_eq!(said[4], format!("{name} has set"));

    let values = json!({
        "Announce the rise": "Off", "Say when it is up": false, "Say the highest point": false,
        "Say when it sets": false, "Say where it is": "Every minute",
    });
    app.call("set", json!({"values": values}));
    let said = listen_to(&mut app, &pass);
    let expected = ((pass.set - pass.rise - 5.0) / 60.0).floor() as usize;
    assert!(said.len().abs_diff(expected) <= 1, "{said:?}");
    assert!(
        said[0].starts_with(&format!("{name}: azimuth ")),
        "{said:?}"
    );
    app.call("set", json!({"values": {"Say where it is": "Every 10°"}}));
    assert!(listen_to(&mut app, &pass).len() > 3);
}

#[gpui::test]
fn speaks_the_language_of_the_app_but_not_while_sending(cx: &mut TestAppContext) {
    let mut app = started(cx, Device::Computer);
    let values = json!({
        "Spoken announcements": true, "Say where it is": "Every 2 min", "Announce": "All with an alarm",
    });
    app.call("set", json!({"values": values}));
    let pass = on_time(&mut app);
    let name = pass.satellite().name;
    for (language, words) in [
        (
            "Deutsch",
            [
                " geht in 2 Minuten im ",
                " ist aufgegangen",
                " Grad",
                " ist untergegangen",
            ],
        ),
        (
            "Türkçe",
            [" 2 dakika sonra ", " doğdu", " derece", " battı"],
        ),
    ] {
        app.call("set", json!({"values": {"Language": language}}));
        let said = listen_to(&mut app, &pass);
        for word in words {
            assert!(said.iter().any(|s| s.contains(word)), "{word}: {said:?}");
        }
        for english in ["rises", "north", "south", "west", "azimuth", "minutes"] {
            let left = said.iter().find(|s| s.to_lowercase().contains(english));
            assert!(english == "west" || left.is_none(), "{english}: {left:?}");
        }
    }
    app.call("set", json!({"values": {"Language": "English"}}));
    // The alarm of any satellite is said when it rings, once.
    alarms(
        &mut app,
        json!({"action": "set", "satellite": name, "minutes": "2"}),
    );
    app.look(|s| {
        s.sat.alarms.voice = Default::default();
        s.ring_alarms(pass.rise - 119.0);
        s.follow_voice(pass.rise - 119.0);
        let said = &s.sat.alarms.voice.said;
        assert_eq!(said.len(), 1, "{said:?}");
        s.transceiver.status.keyed = true;
    });
    // A whole pass while sending: nothing.
    app.look(|s| {
        s.sat.alarms.voice = Default::default();
        s.transceiver.status.keyed = true;
        s.follow_voice(pass.rise);
        s.follow_voice(pass.top);
        assert!(s.transmits_now() && s.sat.alarms.voice.said.is_empty());
        s.transceiver.status.keyed = false;
        // What was missed is not said later.
        s.follow_voice(pass.top + 25.0);
        let mut said = std::mem::take(&mut s.sat.alarms.voice.said).into_iter();
        assert!(said.all(|w| !w.contains("highest") && !w.contains("above")));
        s.say_place();
        assert_eq!(s.sat.alarms.voice.said.len(), 1);
    });
}

/// A port that nobody else has.
fn port() -> u16 {
    let free = TcpListener::bind("127.0.0.1:0").unwrap();
    free.local_addr().unwrap().port()
}

/// The next line that arrives and fits.
#[track_caller]
fn hears(app: &mut Running, stream: &TcpStream, fits: impl Fn(&str) -> bool) -> String {
    stream.set_nonblocking(true).unwrap();
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    let limit = Instant::now() + Duration::from_secs(60);
    while Instant::now() < limit {
        app.look(|s| s.sat.feed.hurry());
        app.wait(0.1);
        std::thread::sleep(Duration::from_millis(20));
        // What has arrived of a line stays in it.
        if reader.read_line(&mut line).is_ok() && line.ends_with('\n') {
            if fits(&line) {
                return line;
            }
            line.clear();
        }
    }
    panic!("nothing fits, the last was {line}");
}

#[gpui::test]
fn other_programs_read_the_satellite(cx: &mut TestAppContext) {
    let mut app = started(cx, Device::Computer);
    let feed = alarms(&mut app, json!({}))["feed"].clone();
    assert_eq!(
        (&feed["on"], &feed["for"]),
        (&json!(false), &json!("This computer"))
    );
    let (port, udp) = (port(), UdpSocket::bind("127.0.0.1:0").unwrap());
    udp.set_nonblocking(true).unwrap();
    app.call("satellite", json!({"satellite": "ISS"}));
    let values = json!({
        "Send satellite data to programs": true, "Port for satellite data": port.to_string(),
        "Send satellite data by UDP to": udp.local_addr().unwrap().to_string(),
        "How often satellite data is sent": "10 times a second",
    });
    app.call("set", json!({"values": values}));
    let limit = Instant::now() + Duration::from_secs(60);
    let client = loop {
        app.wait(0.1);
        std::thread::sleep(Duration::from_millis(20));
        if let Ok(client) = TcpStream::connect(("127.0.0.1", port)) {
            break client;
        }
        assert!(Instant::now() < limit);
    };
    let line = hears(&mut app, &client, |l| l.starts_with("name="));
    assert!(line.starts_with("name=\"ISS\" number=25544 time=") && line.contains(" down_hz="));
    for (format, start) in [("JSON", "{"), ("Nova", "ISS AZ:"), ("Orbitron", "SNISS AZ")] {
        let values = json!({"Format of the satellite data": format});
        app.call("set", json!({"values": values}));
        hears(&mut app, &client, |l| l.starts_with(start));
    }
    let mut packet = [0; 2000];
    let mut packets = 0;
    while udp.recv(&mut packet).is_ok() {
        packets += 1;
    }
    assert!(packets > 3, "{packets}");
    let feed = alarms(&mut app, json!({}))["feed"].clone();
    assert_eq!(
        (&feed["port"], &feed["programs"]),
        (&json!(port), &json!(1))
    );
    assert_eq!(feed["reading"]["name"], "ISS");
    // A repeater has a tone and two frequencies.
    let so50 = SATELLITES.iter().position(|s| s.name == "SO-50").unwrap();
    app.look(|s| {
        s.follow(so50);
        assert_eq!(s.feed_reading(), None, "no orbit is known");
        s.follow(0);
        let links = s.feed_reading().unwrap().links;
        let near = (links.down_hz.unwrap() - 145.8e6).abs();
        assert!(near < 5e3 && links.up_hz.is_none(), "{links:?}");
    });
    app.call("set", json!({"values": {"Port for satellite data": "x"}}));
    assert_eq!(app.look(|s| s.feed_words()), "\"x\" is no port");
    app.call(
        "set",
        json!({"values": {"Send satellite data to programs": false}}),
    );
    app.wait(0.2);
    let feed = alarms(&mut app, json!({}))["feed"].clone();
    assert_eq!((&feed["on"], &feed["port"]), (&json!(false), &Value::Null));
}

#[gpui::test]
fn the_alarms_are_on_the_screen(cx: &mut TestAppContext) {
    for device in [Device::Computer, Device::Ipad, Device::Iphone] {
        let mut app = started(cx, device);
        let pass = next(&mut app);
        let given =
            json!({"action": "set", "satellite": "followed", "minutes": "10, 2", "hours": "8-22"});
        alarms(&mut app, given);
        alarms(&mut app, json!({"action": "pass", "pass": pass.number}));
        app.call("set", json!({"values": {"Spoken announcements": true}}));
        app.listen();
        alarms(&mut app, json!({"action": "show"}));
        app.look(|s| {
            s.sat.alarms.open = Some(crate::sat::alarms::Of::Followed);
            s.sat.alarms.adding = true;
        });
        app.wait(0.2);
        let nodes = app.heard();
        for name in [
            "At any hour",
            "Two tones",
            "Moon",
            "Delete this alarm",
            "One hour later",
        ] {
            assert!(
                nodes.iter().any(|n| n.name == name),
                "{device:?} {name}: {nodes:?}"
            );
        }
        let bell = nodes
            .iter()
            .find(|n| n.name == "Alarm" && n.id.contains("bell"));
        assert_eq!(bell.unwrap().on, Some(true), "{device:?}");
        let all = app.look(|s| (s.screen, s.sat.alarms.open));
        assert_eq!(all.0, Screen::Satellites);
    }
}

#[gpui::test]
fn the_satellite_menu_follows_the_favorites(cx: &mut TestAppContext) {
    let mut app = started(cx, Device::Computer);
    let all = app.look(|s| s.satellites_wanted());
    assert!(all.len() > 2);
    app.look(|s| {
        s.track(all[0]);
        s.step_satellite(1);
        assert_eq!(s.tracked, all[1]);
        s.step_satellite(-1);
        s.step_satellite(-1);
        assert_eq!(s.tracked, *all.last().unwrap());
        s.dialog = Some(Dialog::Radios);
        s.show_alarms();
        assert_eq!((s.dialog, s.screen), (None, Screen::Satellites));
        s.show_sat(View::Schedule);
        assert_eq!(s.sat.view, View::Schedule);
    });
}
