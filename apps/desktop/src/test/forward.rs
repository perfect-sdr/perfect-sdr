// SPDX-License-Identifier: MPL-2.0

//! Contacts on their way between this app and other programs, which are made up here and run on this computer.

use std::io::Write;
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::time::{Duration, Instant};

use gpui::TestAppContext;
use perfect_sdr_logbook::Contact as Entry;
use perfect_sdr_logbook::link::{News, understand};
use perfect_sdr_logbook::tell::{Form, targets};
use perfect_sdr_wait::arrives;
use serde_json::{Value, json};

use super::{ADIF, Device, Running, web};
use crate::forward::*;
use crate::log_tools::{LISTEN_ON, LISTENS, OPEN};
use crate::station::{clock, date};
use crate::words::{self, tests};

/// Another program that hears about contacts.
struct Program(UdpSocket);

impl Program {
    fn new() -> Self {
        Self(UdpSocket::bind("127.0.0.1:0").unwrap())
    }

    fn address(&self) -> String {
        self.0.local_addr().unwrap().to_string()
    }

    /// The next thing it hears, with the text.
    #[track_caller]
    fn hear(&self, app: &mut Running) -> (News, String) {
        let limit = Instant::now() + Duration::from_secs(60);
        while arrives(&self.0, Duration::from_millis(10)).is_err() {
            assert!(Instant::now() < limit, "nothing was sent");
            app.wait(0.2);
        }
        let mut packet = vec![0; 65_536];
        let length = self.0.recv(&mut packet).unwrap();
        let text = String::from_utf8(packet[..length].to_vec()).unwrap();
        let mut heard = understand(text.as_bytes()).unwrap();
        assert_eq!(
            (heard.program.as_str(), heard.news.len()),
            ("Perfect SDR", 1)
        );
        (heard.news.remove(0), text)
    }

    #[track_caller]
    fn hears_nothing(&self, app: &mut Running) {
        app.wait(1.0);
        let heard = arrives(&self.0, Duration::from_millis(100));
        assert!(heard.is_err(), "{}", self.hear(app).1);
    }
}

fn started(cx: &mut TestAppContext) -> Running {
    let mut app = Running::start(cx, Device::Computer);
    let own = json!({"Callsign": "Q9XYZ", "Grid locator": "IO91"});
    app.call("set", json!({"values": own}));
    app
}

fn set(app: &mut Running, name: &str, value: Value) {
    app.call("set", json!({"values": {name: value}}));
}

fn state(app: &mut Running) -> Value {
    app.call("logbook", json!({"action": "programs"}))
}

/// Listens on a free port for other programs.
fn listening(app: &mut Running) -> u16 {
    // The same number has to be free for TCP as well, and other tests use ports too.
    let port = || Program::new().0.local_addr().unwrap().port();
    let mut ports = std::iter::repeat_with(port);
    let free = ports
        .find(|p| TcpListener::bind(("127.0.0.1", *p)).is_ok())
        .unwrap();
    set(app, LISTEN_ON, json!(free.to_string()));
    set(app, LISTENS, json!(true));
    app.wait(1.0);
    assert_eq!(state(app)["state"], format!("Listens on port {free}"));
    free
}

#[track_caller]
fn entry_of(app: &mut Running, call: &str, fits: impl Fn(&Entry) -> bool) -> Entry {
    let limit = Instant::now() + Duration::from_secs(60);
    loop {
        let found = app.look(|s| {
            let contact = s.contacts.iter().find(|c| c.call == call)?;
            s.entry(&contact.id)
        });
        if let Some(entry) = found.clone().filter(&fits) {
            return entry;
        }
        assert!(Instant::now() < limit, "{call}: {found:?}");
        std::thread::sleep(Duration::from_millis(10));
        app.wait(0.2);
    }
}

fn adif(program: &str, call: &str, more: &str) -> String {
    let (day, time) = (date().replace('-', ""), clock().replace(':', ""));
    format!(
        "<PROGRAMID:{}>{program}<EOH><CALL:{}>{call}<QSO_DATE:8>{day}<TIME_ON:6>{time}<BAND:3>20m<MODE:3>FT8{more}<EOR>",
        program.len(),
        call.len()
    )
}

#[gpui::test]
fn tells_other_programs_what_happens(cx: &mut TestAppContext) {
    let (n1mm, plain) = (Program::new(), Program::new());
    let mut app = started(cx);
    app.call("logbook", json!({"action": "import", "adif": ADIF}));
    let to = format!("{} {}/ADIF", n1mm.address(), plain.address());
    set(&mut app, TO, json!(to));
    set(&mut app, SENDS, json!(true));
    // What was there before is old.
    n1mm.hears_nothing(&mut app);

    let new = json!({"call": "Q1ABC", "frequency_hz": 14_074_000, "mode": "FT8", "name": "Eva"});
    let id = app.call("log_contact", new)["id"].clone();
    let (news, _) = n1mm.hear(&mut app);
    let News::Logged(Some(there), contact) = news else {
        panic!("{news:?}")
    };
    let known = [
        ("CALL", "Q1ABC"),
        ("MODE", "FT8"),
        ("FREQ", "14.074"),
        ("NAME", "Eva"),
    ];
    for (name, text) in known.into_iter().chain([("STATION_CALLSIGN", "Q9XYZ")]) {
        assert_eq!(contact.get(name), text, "{name}");
    }
    let (news, _) = plain.hear(&mut app);
    assert!(matches!(news, News::Logged(None, c) if c.get("MY_GRIDSQUARE") == "IO91"));

    // The state at an online log is nothing for others.
    let mark = json!({"id": id, "fields": {"LOTW_QSL_SENT": "Y"}});
    app.call("contact", mark);
    n1mm.hears_nothing(&mut app);
    app.call("contact", json!({"id": id, "call": "Q1ABD"}));
    let (news, text) = n1mm.hear(&mut app);
    assert!(matches!(news, News::Replaced(id, c) if id == there && c.get("CALL") == "Q1ABD"));
    assert!(text.contains("<oldcall>Q1ABC</oldcall>"));
    app.call("contact", json!({"id": id, "action": "delete"}));
    assert_eq!(n1mm.hear(&mut app).0, News::Deleted(there));
    // ADIF has no words for these.
    plain.hears_nothing(&mut app);

    let sending = state(&mut app)["sending"].clone();
    assert_eq!(sending["to"][0]["sent"], 3, "{sending}");
    assert_eq!(sending["to"][0]["last"], "Q1ABD, deleted", "{sending}");
    assert_eq!(sending["to"][1]["sent"], 1, "{sending}");
    assert_eq!(sending["to"][1]["form"], "ADIF");

    // Many at once are an import.
    let many: String = (0..26)
        .map(|i| {
            adif("", &format!("Q{i}XX"), "")
                .split_once("<EOH>")
                .unwrap()
                .1
                .to_string()
        })
        .collect();
    let many = format!("<EOH>{many}");
    app.call("logbook", json!({"action": "import", "adif": many}));
    n1mm.hears_nothing(&mut app);
    let words = state(&mut app)["sending"]["state"].clone();
    assert!(words.as_str().unwrap().contains("26 contacts"), "{words}");
    app.look(|s| s.open_log_tab("Other programs"));
    app.wait(0.2);

    // Nobody is there any more, or the address is none.
    #[cfg(target_os = "linux")]
    {
        drop(n1mm);
        app.call(
            "log_contact",
            json!({"call": "Q3ABC", "frequency_hz": 7_100_000}),
        );
        app.wait(1.0);
        let sending = state(&mut app)["sending"].clone();
        let problem = sending["to"][0]["problem"].as_str().unwrap();
        assert!(problem.starts_with("No program listens at"), "{sending}");
    }
    set(&mut app, TO, json!("127.0.0.1"));
    app.wait(0.5);
    let words = state(&mut app)["sending"]["state"].clone();
    assert!(words.as_str().unwrap().contains("no address"), "{words}");
    set(&mut app, SENDS, json!(false));
    app.wait(0.5);
    assert_eq!(state(&mut app)["sending"]["state"], "Off");
}

#[gpui::test]
fn sends_nothing_round_and_round(cx: &mut TestAppContext) {
    let (other, sender) = (Program::new(), Program::new());
    let mut app = started(cx);
    let port = listening(&mut app);
    set(&mut app, SENDS, json!(true));
    // The own port is no other program.
    set(&mut app, TO, json!(format!("127.0.0.1:{port}")));
    let new = json!({"call": "Q1ABC", "frequency_hz": 14_074_000, "mode": "FT8"});
    app.wait(0.5);
    app.call("log_contact", new);
    app.wait(1.0);
    let now = state(&mut app);
    let refused = now["sending"]["to"][0]["problem"].as_str().unwrap();
    assert!(refused.contains("itself listens"), "{now}");
    assert_eq!(
        (&now["sending"]["to"][0]["sent"], &now["programs"]),
        (&json!(0), &json!([]))
    );

    set(&mut app, TO, json!(other.address()));
    app.wait(0.5);
    let send = |text: &str| {
        let sent = sender.0.send_to(text.as_bytes(), ("127.0.0.1", port));
        assert_eq!(sent.unwrap(), text.len());
    };
    send(&adif("Other log", "Q2ABC", ""));
    entry_of(&mut app, "Q2ABC", |_| true);
    other.hears_nothing(&mut app);
    // A person changes it here, and that is news.
    let id = app.look(|s| {
        s.contacts
            .iter()
            .find(|c| c.call == "Q2ABC")
            .unwrap()
            .id
            .clone()
    });
    app.call("contact", json!({"id": id, "comment": "Nice"}));
    let (news, text) = other.hear(&mut app);
    assert!(matches!(news, News::Replaced(_, c) if c.get("COMMENT") == "Nice"));
    // The other one tells it again, with a change of its own. There is still only one.
    send(&text.replace("Nice", "Very nice"));
    entry_of(&mut app, "Q2ABC", |e| e.get("COMMENT") == "Very nice");
    other.hears_nothing(&mut app);
    assert_eq!(app.look(|s| s.contacts.len()), 2);
    // This one only sends, so the others may know.
    send(&adif("JTAlert", "Q3ABC", ""));
    assert!(matches!(other.hear(&mut app).0, News::Logged(_, c) if c.get("CALL") == "Q3ABC"));
}

#[gpui::test]
fn completes_what_other_programs_send(cx: &mut TestAppContext) {
    let sender = Program::new();
    let mut app = started(cx);
    let port = listening(&mut app);
    let send = |text: &str| {
        let sent = sender.0.send_to(text.as_bytes(), ("127.0.0.1", port));
        assert_eq!(sent.unwrap(), text.len());
    };
    // The callbook knows more, a moment later.
    let person =
        r#"{"callsign":"Q1ABC","nick":"Eva","qth":"Teststadt","location":{"grid":"JO40AB"}}"#;
    let (server, asked) = web(vec![("200 OK", person)]);
    set(&mut app, "HamQTH key", json!("hqk_1"));
    app.look(|s| s.lookup.server = Some(server));
    send(&adif("One", "Q1ABC", "<GRIDSQUARE:4>JO41"));
    let entry = entry_of(&mut app, "Q1ABC", |e| !e.get("NAME").is_empty());
    for (name, text) in [
        ("NAME", "Eva"),
        ("QTH", "Teststadt"),
        ("GRIDSQUARE", "JO41"),
        ("STATION_CALLSIGN", "Q9XYZ"),
        ("MY_GRIDSQUARE", "IO91"),
    ] {
        assert_eq!(entry.get(name), text, "{name}");
    }
    assert_eq!(asked.join().unwrap().len(), 1);
}

#[gpui::test]
fn takes_the_grid_from_the_callbook(cx: &mut TestAppContext) {
    let sender = Program::new();
    let mut app = started(cx);
    let port = listening(&mut app);
    let person = r#"{"callsign":"Q1ABC","nick":"Eva","location":{"grid":"JO40AB"}}"#;
    let (server, asked) = web(vec![("200 OK", person)]);
    set(&mut app, "HamQTH key", json!("hqk_1"));
    app.look(|s| s.lookup.server = Some(server));
    set(&mut app, GRID, json!("From the callbook"));
    set(&mut app, ADDS, json!(false));
    for band in ["<GRIDSQUARE:4>JO41", "<GRIDSQUARE:4>JO41<BAND:3>40m"] {
        // The first one has to wait for the answer, for the second one it is there.
        let text = adif("One", "Q1ABC", band);
        sender
            .0
            .send_to(text.as_bytes(), ("127.0.0.1", port))
            .unwrap();
        let entry = entry_of(&mut app, "Q1ABC", |e| e.get("GRIDSQUARE") == "JO40AB");
        assert_eq!(entry.get("STATION_CALLSIGN"), "");
    }
    assert_eq!(asked.join().unwrap().len(), 1);
}

#[gpui::test]
fn hears_connections_and_names_what_it_does_not_know(cx: &mut TestAppContext) {
    let mut app = started(cx);
    let port = listening(&mut app);
    let mut program = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let day = date();
    let text = format!(
        "<contactinfo><app>Contest</app><timestamp>{day} 01:02:03</timestamp><call>Q1ABC</call><band>14</band>\
         <mode>CW</mode><colour>red</colour><mycall>Q9XYZ/P</mycall></contactinfo>"
    );
    program.write_all(text.as_bytes()).unwrap();
    let entry = entry_of(&mut app, "Q1ABC", |_| true);
    // On the way with another callsign, so nothing about the station at home belongs to it.
    assert_eq!(entry.get("STATION_CALLSIGN"), "Q9XYZ/P");
    assert_eq!(entry.get("MY_GRIDSQUARE"), "");
    let now = state(&mut app);
    assert_eq!(
        now["programs"][0]["unknown_names"],
        json!(["colour"]),
        "{now}"
    );

    // Only at one address, which has to be one of this computer.
    set(&mut app, OPEN, json!(true));
    set(&mut app, LISTEN_AT, json!("192.0.2.1"));
    app.wait(1.0);
    let now = state(&mut app)["state"].clone();
    assert!(
        now.as_str()
            .unwrap()
            .contains("no address of this computer"),
        "{now}"
    );
    set(&mut app, LISTEN_AT, json!("127.0.0.1"));
    app.wait(1.0);
    // The thread before needs a moment to let go of the port, so it is tried again by itself.
    let limit = Instant::now() + Duration::from_secs(20);
    let listens = json!(format!("Listens on port {port}"));
    while state(&mut app)["state"] != listens {
        assert!(Instant::now() < limit, "{}", state(&mut app));
        std::thread::sleep(Duration::from_millis(50));
        app.wait(0.5);
    }
}

/// Draws the page as it looks while something happens, and reads out what stands on it only then.
#[gpui::test]
fn speaks_other_languages_about_it(cx: &mut TestAppContext) {
    let other = Program::new();
    let mut app = started(cx);
    let port = listening(&mut app);
    let to = format!("{} 127.0.0.1:{port}", other.address());
    set(&mut app, TO, json!(to));
    set(&mut app, SENDS, json!(true));
    app.wait(0.5);
    for (language, new) in [("Deutsch", "neu"), ("Türkçe", "yeni")] {
        set(&mut app, "Language", json!(language));
        app.look(|_| tests::missed());
        app.look(|s| s.open_log_tab("Other programs"));
        app.wait(0.2);
        app.call(
            "log_contact",
            json!({"call": "Q1ABC", "frequency_hz": 7_100_000}),
        );
        app.wait(1.0);
        let guide = GUIDE.iter().flat_map(|g| [g.0, g.1]);
        let texts = HELP.iter().flat_map(|h| [h.0, h.1]).chain(guide);
        app.look(|_| texts.for_each(|t| _ = words::t(t)));
        assert_eq!(
            app.look(|_| words::t("Q1ABC, new")),
            format!("Q1ABC, {new}")
        );
        let mut problems = vec![
            targets("a", Form::N1mm).unwrap_err(),
            targets("127.0.0.1:5/x", Form::N1mm).unwrap_err(),
            "3 sent, last at 21:46 UTC: Q1ABC, changed".into(),
            "Listens on port 5. Port 6 works over UDP, but not over TCP".into(),
            "Every new contact is sent. 26 contacts at once were too many and were not sent".into(),
            "No program listens at 127.0.0.1:12060".into(),
            "It also sends what has no place here: colour".into(),
        ];
        problems.extend(
            app.look(|s| s.sent_contacts())
                .into_iter()
                .map(|s| s.problem),
        );
        for text in problems.iter().filter(|t| !t.is_empty()) {
            let shown = app.look(|_| words::t(text.clone()));
            let english = ["contact", "listens", "address", "place", "sent", "with"];
            let left = english.iter().find(|w| shown.contains(**w));
            assert_eq!(left, None, "{language}: {shown}");
        }
        let missed = app.look(|_| tests::missed());
        // Names and units are the same everywhere.
        let is_word = |w: &str| w.len() > 3 && w.chars().all(|c| c.is_ascii_lowercase());
        let unknown = |t: &&String| t.split(' ').any(is_word);
        let missed: Vec<_> = missed.iter().filter(unknown).collect();
        assert!(missed.is_empty(), "{language}: {missed:#?}");
    }
}
