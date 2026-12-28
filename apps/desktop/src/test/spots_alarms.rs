// SPDX-License-Identifier: MPL-2.0

//! Alarms and nodes in the whole app. The nodes, the mail server, the program on the network and the voice are made up,
//! and there is no sound and no light.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, UdpSocket};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use gpui::TestAppContext;
use perfect_sdr_notify::speech::{Speaker, Speech, Voice};
use serde_json::{Value, json};

use super::spots::{hears, node, service, waits};
use super::{Device, Running};
use crate::cluster::ways;
use crate::config;
use crate::station::{Dialog, Screen, Station, now};
use crate::words::tests;

/// Notes what it should read.
struct Recorder(Sender<Speech>);

impl Voice for Recorder {
    fn speak(&mut self, speech: &Speech, _: &dyn Fn() -> bool) -> Result<(), String> {
        let _ = self.0.send(speech.clone());
        Ok(())
    }
}

/// Takes letters, and passes on what is in each of them.
fn mail_server() -> (u16, Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (sender, letters) = channel();
    std::thread::spawn(move || {
        while let Ok((mut stream, _)) = listener.accept() {
            let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
            stream.write_all(b"220 mail.example\r\n").unwrap();
            let mut letter = String::new();
            while let Some(Ok(line)) = lines.next() {
                let answer = match line.split_whitespace().next().unwrap_or("") {
                    "DATA" => {
                        stream.write_all(b"354 go on\r\n").unwrap();
                        let text = lines.by_ref().map_while(Result::ok);
                        for line in text.take_while(|l| l != ".") {
                            letter += &(line + "\n");
                        }
                        "250 taken"
                    }
                    "QUIT" => "221 bye",
                    _ => "250 fine",
                };
                if stream
                    .write_all(format!("{answer}\r\n").as_bytes())
                    .is_err()
                {
                    break;
                }
            }
            if sender.send(letter).is_err() {
                return;
            }
        }
    });
    (port, letters)
}

/// A node that answers each line as told, until nothing is returned.
fn answering(answer: fn(&str) -> &'static str) -> (String, Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let (sender, heard) = channel();
    std::thread::spawn(move || {
        while let Ok((mut stream, _)) = listener.accept() {
            stream.write_all(b"login: ").unwrap();
            let lines = BufReader::new(stream.try_clone().unwrap()).lines();
            for line in lines.map_while(Result::ok) {
                let _ = stream.write_all(answer(&line).as_bytes());
                if sender.send(line).is_err() {
                    return;
                }
            }
        }
    });
    (address, heard)
}

const SPOT: &str = "DX de Q2XYZ:     14025.0  Q1ABC        CW up 2\r\n";

fn set(app: &mut Running, values: Value) {
    app.call("set", json!({"values": values}));
}

fn typed(app: &mut Running, values: &[(&'static str, &str)]) {
    app.look(|s| {
        for (name, text) in values {
            assert!(s.texts.contains_key(name), "{name}");
            s.texts.insert(name, text.to_string());
        }
    });
    app.wait(0.5);
}

#[gpui::test]
fn an_alarm_is_told_in_every_way(cx: &mut TestAppContext) {
    let (port, letters) = mail_server();
    let network = UdpSocket::bind("127.0.0.1:0").unwrap();
    network
        .set_read_timeout(Some(Duration::from_secs(60)))
        .unwrap();
    let (address, _heard) = node(SPOT);
    let (sender, spoken) = channel();
    let mut app = Running::start(cx, Device::Computer);
    app.look(|s| s.cluster.alerts.telling.speaker = Some(Speaker::with(Recorder(sender))));
    let own = "[[alarms]]\ntitle = \"Everything\"\ncalls = \"Q1*\"\n";
    app.call("spots", json!({"action": "save_alarm", "definition": own}));
    // The ways are chosen on the page.
    app.look(|s| s.open_alarm(0));
    app.look(|s| {
        for way in ["Voice", "E-mail", "Light", "Network"] {
            let press = s.alarm_editor().into_iter().find_map(|p| match p {
                crate::cluster::parts::Part::Buttons(all) => {
                    all.into_iter().find(|b| b.label == *way)
                }
                _ => None,
            });
            (press.unwrap().act)(s);
        }
        s.set_option("Sound of the alarm", "Bell");
    });
    set(
        &mut app,
        json!({
            "Callsign": "Q0ABC", "Mail provider": "Own server", "Mail server": "127.0.0.1", "Mail port": port.to_string(),
            "Mail from": "q0abc@example.com", "Mail to": "q0abc@example.com", "Spell callsigns": true,
            "Speech speed": 60, "Network address for alarms": network.local_addr().unwrap().to_string(),
            "Cluster address": address, "DX cluster": true,
        }),
    );
    let speech = waits(&mut app, "the voice", |_| spoken.try_recv().ok());
    assert!(speech.text.contains("20 m"), "{speech:?}");
    assert!(
        !speech.text.contains("Q1ABC") && speech.rate == 60,
        "{speech:?}"
    );
    let letter = waits(&mut app, "the letter", |_| letters.try_recv().ok());
    assert!(letter.contains("Subject: Q1ABC on 20 m"), "{letter}");
    assert!(letter.contains("heard by Q2XYZ"), "{letter}");
    let mut buffer = [0; 1000];
    let length = network.recv(&mut buffer).unwrap();
    let message: Value = serde_json::from_slice(&buffer[..length]).unwrap();
    assert_eq!(
        (&message["kind"], &message["title"]),
        (&json!("alarm"), &json!("Q1ABC on 20 m"))
    );
    let done = app.look(|s| s.cluster.alerts.telling.done.clone());
    assert_eq!(done, ["sound Bell", "light Green 10 s"]);
    app.look(|s| {
        let spot = s.cluster.spots.iter().next().cloned().unwrap();
        assert!(s.has_rung(&spot));
        // Nothing goes on when the app ends.
        s.close_alerts();
        assert_eq!(s.cluster.alerts.telling.done.last().unwrap(), "dark");
        assert!(!s.cluster.alerts.telling.speaker.as_ref().unwrap().is_busy());
    });
}

/// No more than one letter in a minute, with everything that came meanwhile.
#[gpui::test]
fn alarms_by_mail_are_put_together(cx: &mut TestAppContext) {
    let (port, letters) = mail_server();
    let mut app = Running::start(cx, Device::Computer);
    set(
        &mut app,
        json!({
            "Mail provider": "Own server", "Mail server": "127.0.0.1", "Mail port": port.to_string(),
            "Mail from": "q0abc@example.com", "Mail to": "q0abc@example.com",
            "Send alarms by e-mail": true,
        }),
    );
    app.look(|s| s.alert_about("ft8", "Q1ABC calls", "On 20 m"));
    let first = waits(&mut app, "the letter", |_| letters.try_recv().ok());
    assert!(first.contains("Subject: Q1ABC calls"), "{first}");
    app.look(|s| s.alert_about("ft8", "Q2ABC calls", "On 20 m"));
    app.look(|s| s.alert_about("ft8", "Q3ABC calls", "On 20 m"));
    app.wait(3.0);
    std::thread::sleep(Duration::from_millis(200));
    assert!(letters.try_recv().is_err());
    app.look(|s| s.cluster.alerts.telling.post.gap = Some(0.0));
    let second = waits(&mut app, "the second letter", |_| letters.try_recv().ok());
    assert!(second.contains("Subject: 2 alarms"), "{second}");
    assert!(second.contains("Q2ABC calls") && second.contains("Q3ABC calls"));

    // What went wrong is said, and the page shows it.
    set(&mut app, json!({"Mail to": ""}));
    waits(&mut app, "the problem", |app| {
        app.look(|s| {
            s.test_mail();
            let notice = s.notice.clone()?.0;
            notice.contains("who gets").then_some(())
        })
    });
}

#[gpui::test]
fn alarms_are_changed_on_every_screen(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = Running::start(cx, device);
        app.look(|s| s.open_alarms());
        app.wait(0.5);
        app.look(|s| s.add_alarm());
        app.wait(0.5);
        typed(
            &mut app,
            &[
                ("Alarm title", "Far away"),
                ("Alarm callsigns", "/^Q[1-3/"),
                ("Alarm minutes", "10"),
                ("Alarm note", "x"),
                ("Find a country", "japan"),
            ],
        );
        let rule = |app: &mut Running| app.look(|s| s.cluster.kept.rules[0].clone());
        let first = rule(&mut app);
        assert_eq!((first.title.as_str(), first.every), ("Far away", 600.0));
        assert!(first.is_empty(), "a broken pattern is not taken over");
        typed(&mut app, &[("Alarm callsigns", "/^Q[1-3]/")]);
        assert_eq!(rule(&mut app).calls.text(), "/^Q[1-3]/");

        // Every page, with something in it.
        app.press(130, |s| {
            s.dialog = None;
            s.open_alarms();
            if s.cluster.kept.rules.is_empty() {
                s.add_alarm();
            }
            s.open_alarm(0);
        });
        app.press(130, |s| {
            s.dialog = None;
            s.open_alarms();
        });
        app.press(130, |s| {
            s.show(Screen::Spots);
            s.open_cluster();
        });
        app.press(130, |s| {
            if s.cluster.kept.nodes.is_empty() {
                s.add_node();
            }
            s.dialog = None;
            s.open_node(0);
        });
        app.press(130, |s| {
            s.open_settings(ways::PAGE);
            assert!(s.dialog == Some(Dialog::Settings));
        });
    }
}

#[gpui::test]
fn the_list_of_alarms_is_kept(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let titles = |app: &mut Running| {
        app.look(|s| {
            let rules = s.cluster.kept.rules.iter();
            rules.map(|r| r.title.clone()).collect::<Vec<_>>()
        })
    };
    let own = "[[alarms]]\ntitle = \"One\"\ncalls = \"Q1ABC\"\n\
        [[alarms]]\ntitle = \"Two\"\ncalls = \"DE-0001\"\n[[alarms]]\ntitle = \"New countries\"\ncalls = \"Q9*\"\n";
    let call = |app: &mut Running, given: Value| app.call("spots", given);
    call(&mut app, json!({"action": "save_alarm", "definition": own}));
    assert_eq!(titles(&mut app), ["One", "Two", "New countries 2"]);
    call(&mut app, json!({"action": "move_alarm", "title": "Two"}));
    call(&mut app, json!({"action": "copy_alarm", "title": "Two"}));
    assert_eq!(titles(&mut app), ["Two", "Two 2", "One", "New countries 2"]);
    call(
        &mut app,
        json!({"action": "delete_alarm", "title": "Two 2"}),
    );
    let state = call(&mut app, json!({"action": "switch_alarm", "title": "Two"}));
    assert_eq!(state["alarms"][0], json!({"title": "Two", "on": false}));

    // Which would ring, and why.
    let line = "DX de Q2XYZ: 14025.0 Q1ABC CW";
    let said = call(&mut app, json!({"action": "test_alarms", "line": line}));
    assert_eq!(
        said["would_ring"],
        json!([{"title": "One", "why": "Q1ABC"}])
    );
    assert!(
        app.try_call("spots", json!({"action": "test_alarms", "line": "hello"}))
            .is_err()
    );

    // To a file and back.
    let file = config::folder().unwrap().join("mine.toml");
    app.look(|s| s.save_alarms(&file).unwrap());
    app.look(|s| s.delete_alarm(2));
    app.look(|s| s.load_alarms(&file).unwrap());
    assert_eq!(titles(&mut app), ["Two", "One", "New countries 2"]);
    assert!(
        app.look(|s| s.load_alarms(&file.with_extension("none")))
            .is_err()
    );

    // They are there after a restart.
    let mut app = app.start_again(cx);
    app.wait(0.5);
    assert_eq!(titles(&mut app), ["Two", "One", "New countries 2"]);
}

#[gpui::test]
fn alarms_can_be_silent(cx: &mut TestAppContext) {
    let (address, _heard) = node(SPOT);
    let mut app = Running::start(cx, Device::Computer);
    app.wait(0.5);
    app.look(|s| s.silence("15 min"));
    let words = app.look(|s| s.silence_words()).unwrap();
    assert!(words.starts_with("Alarms are silent until"), "{words}");
    let values = json!({
        "Callsign": "Q0ABC", "Cluster address": address, "Spot alarm": "Q1*", "DX cluster": true, "Alarm sound": "Bell",
    });
    set(&mut app, values);
    waits(&mut app, "the spot", |app| {
        app.look(|s| (!s.cluster.spots.is_empty()).then_some(()))
    });
    app.wait(1.0);
    assert!(app.look(|s| s.cluster.rung.is_empty()));
    // What belongs to nobody's list says something, but not aloud.
    app.look(|s| s.alert_about("ft8", "Q1ABC calls", "x"));
    assert!(app.look(|s| s.cluster.alerts.telling.done.is_empty()));
    app.look(|s| s.cluster.rules.silent_until = Some(now() - 1.0));
    app.wait(1.0);
    assert!(app.look(|s| !s.is_silenced()));

    // Nobody knows how much of an hour was left, but silence without an end stays.
    app.look(|s| s.silence(ways::UNTIL_ON));
    app.look(|s| s.save());
    let mut app = app.start_again(cx);
    app.wait(0.5);
    assert!(app.look(|s| s.is_silenced() && s.cluster.rules.silent));
    app.look(|s| s.silence("1 h"));
    app.look(|s| s.save());
    let mut app = app.start_again(cx);
    app.wait(0.5);
    assert!(app.look(|s| !s.is_silenced() && !s.cluster.rules.is_silent(now())));
}

#[gpui::test]
fn a_sound_of_ones_own_is_kept(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let file = config::folder().unwrap().join("My horn.wav");
    std::fs::write(&file, crate::mcp::wav(&[[0.5, 0.5]; 4800], 48_000)).unwrap();
    app.look(|s| s.add_alarm_sound(&file).unwrap());
    app.look(|s| s.hear_sound(ways::SOUND));
    assert_eq!(
        app.look(|s| s.cluster.alerts.telling.done.clone()),
        ["sound My horn"]
    );
    std::fs::write(&file, "no sound").unwrap();
    assert!(app.look(|s| s.add_alarm_sound(&file)).is_err());
    app.look(|s| s.save());
    let mut app = app.start_again(cx);
    assert_eq!(app.look(|s| s.option(ways::SOUND)), "My horn");
}

#[gpui::test]
fn several_nodes_are_connected(cx: &mut TestAppContext) {
    // One wants a password, on the other somebody has the callsign already.
    let (closed, first) = answering(|line| match line {
        "Q0ABC" => "password: ",
        "made-up" => {
            "Hello Q0ABC, this is Q0NODE running DXSpider\r\nQ0ABC de Q0NODE dxspider >\r\n"
        }
        _ => "",
    });
    let (busy, second) = answering(|line| match line {
        "Q0ABC-3" => "Sorry Q0ABC-3 is already connected\r\n",
        "Q0ABC-4" => "Hello Q0ABC-4, this is Q0OTHER\r\n",
        _ => "",
    });
    let mut app = Running::start(cx, Device::Ipad);
    let own = format!("[[nodes]]\ntitle = \"Club\"\naddress = \"{closed}\"\n");
    let given = json!({"action": "save_node", "definition": own, "password": "made-up"});
    let answer = app.call("spots", given);
    assert!(!answer.to_string().contains("made-up"));
    let own =
        format!("[[nodes]]\ntitle = \"Friends\"\naddress = \"{busy}\"\nssid = 3\non = true\n");
    app.call("spots", json!({"action": "save_node", "definition": own}));
    app.call("spots", json!({"action": "choose_node", "title": "Club"}));
    set(
        &mut app,
        json!({
            "Callsign": "Q0ABC", "Operator name": "Made Up", "Grid locator": "KN41", "First spots": "25",
            "First WWV reports": "5", "Next SSID if the name is taken": true, "Tell the node who I am": true,
            "Cluster commands": "set/dx/filter 1", "DX cluster": true,
        }),
    );
    let words = waits(&mut app, "both connections", |app| {
        app.look(|s| {
            let states = s.node_states();
            let there = states.iter().all(|s| s.0.ends_with("Connected"));
            (states.len() == 2 && there).then(|| s.connection_heading().unwrap())
        })
    });
    assert!(
        words.contains("Club") && words.contains("and 1 more"),
        "{words}"
    );
    let mut told: Vec<String> = Vec::new();
    waits(&mut app, "what the node is told", |_| {
        told.extend(first.try_iter());
        let wanted = [
            "Q0ABC",
            "made-up",
            "set/name Made Up",
            "sh/dx 25",
            "sh/wwv 5",
            "set/dx/filter 1",
        ];
        wanted
            .iter()
            .all(|w| told.iter().any(|t| t == w))
            .then_some(())
    });
    hears(&second, "Q0ABC-3");
    hears(&second, "Q0ABC-4");
    let spot =
        json!({"action": "send", "call": "Q6ABC", "comment": "hi", "frequency_hz": 21025000});
    app.call("spots", spot);
    hears(&first, "DX 21025.0 Q6ABC hi");
    app.wait(1.0);
    std::thread::sleep(Duration::from_millis(300));
    assert!(
        second
            .try_iter()
            .all(|l| !l.starts_with("DX") && l != "set/dx/filter 1")
    );

    // The password is in the file for passwords only.
    app.wait(4.0);
    app.look(|s| s.save());
    let read = |name: &str| std::fs::read_to_string(config::folder().unwrap().join(name)).unwrap();
    assert!(read("accounts.json").contains("made-up"));
    assert!(!read("desktop.conf").contains("made-up") && !read("spots.toml").contains("made-up"));
    let mut app = app.start_again(cx);
    app.wait(0.5);
    assert_eq!(
        app.look(|s| s.text("Cluster password").to_string()),
        "made-up"
    );
    let private = app.look(|s| s.private());
    assert!(private.iter().any(|p| p.0 == "made-up"));
}

/// Services that only send are left out when somebody wants to tell others about a station.
#[gpui::test]
fn a_spot_needs_a_real_node(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let send = json!({"action": "send", "call": "Q6ABC", "frequency_hz": 21025000});
    let error = app.try_call("spots", send).unwrap_err();
    assert!(error.contains("off"), "{error}");
}

#[gpui::test]
fn passwords_of_nodes_belong_to_their_address(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    typed(&mut app, &[("Cluster address", "one.example:7300")]);
    typed(&mut app, &[("Cluster password", "first one")]);
    typed(&mut app, &[("Cluster address", "two.example:7300")]);
    let shown = |app: &mut Running| app.look(|s| s.text("Cluster password").to_string());
    assert_eq!(shown(&mut app), "");
    typed(&mut app, &[("Default cluster password", "usual")]);
    typed(&mut app, &[("Cluster address", "One.example:7300")]);
    assert_eq!(shown(&mut app), "first one");

    // The own node with the same address shows the same.
    app.call(
        "spots",
        json!({"action": "connect_node_too", "title": "Germany"}),
    );
    app.look(|s| s.add_node());
    typed(
        &mut app,
        &[
            ("Node title", "Mine"),
            ("Node address", "three.example:7300"),
        ],
    );
    typed(&mut app, &[("Node password", "third")]);
    typed(&mut app, &[("Cluster address", "three.example:7300")]);
    assert_eq!(shown(&mut app), "third");
    typed(&mut app, &[("Cluster password", "changed")]);
    app.wait(1.0);
    assert_eq!(app.look(|s| s.text("Node password").to_string()), "changed");
    assert_eq!(shown(&mut app), "changed");
}

#[gpui::test]
fn the_newest_list_of_nodes_is_loaded(cx: &mut TestAppContext) {
    let list = "Made up | Nowhere | dx.example:7300 | DXSpider | skimmers\n".to_string();
    let (server, asked) = service(list);
    let mut app = Running::start(cx, Device::Iphone);
    app.wait(0.5);
    let before = app.call("spots", json!({"action": "nodes"}));
    assert!(before["nodes"].as_array().unwrap().len() > 40);
    app.look(|s| s.cluster.servers.nodes = format!("{server}/nodes.txt"));
    app.call("spots", json!({"action": "load_nodes"}));
    let nodes = waits(&mut app, "the list", |app| {
        let nodes = app.call("spots", json!({"action": "nodes"}))["nodes"].clone();
        (nodes.as_array().unwrap().len() == 1).then_some(nodes)
    });
    assert_eq!(nodes[0]["title"], "Made up");
    assert!(asked.recv().unwrap().contains("/nodes.txt"));
    // It is there after a restart.
    let mut app = app.start_again(cx);
    app.wait(0.5);
    let nodes = app.call("spots", json!({"action": "nodes"}))["nodes"].clone();
    assert_eq!(nodes.as_array().unwrap().len(), 1);
}

/// What the pages say has a line in the files of all languages.
#[gpui::test]
fn alarms_speak_other_languages(cx: &mut TestAppContext) {
    // Names, and what is the same in every language.
    const SAME: [&str; 7] = [
        "switch alarm",
        "switch node",
        "DX cluster",
        "DXSpider",
        "sh/dx",
        "name:port",
        "DX de",
    ];
    for language in ["Deutsch", "Türkçe"] {
        for device in [Device::Computer, Device::Iphone] {
            let mut app = Running::start(cx, device);
            set(
                &mut app,
                json!({"Language": language, "Show info buttons": true}),
            );
            let own = "[[alarms]]\ntitle = \"DX\"\ncalls = \"Q1*\"\ncountries = [\"JA\"]\nwants = \"CQ zone: Ever\"\nfilter = \"Gone\"\n";
            app.call("spots", json!({"action": "save_alarm", "definition": own}));
            app.listen();
            tests::missed();
            let pages: [fn(&mut Station); 6] = [
                |s| s.show(Screen::Spots),
                |s| s.open_alarms(),
                |s| s.open_alarm(0),
                |s| s.open_cluster(),
                |s| {
                    s.add_node();
                    s.texts.insert("Node address", "a.example:1".into());
                },
                |s| s.silence("15 min"),
            ];
            for page in pages {
                app.look(page);
                app.wait(0.5);
            }
            typed(
                &mut app,
                &[("Alarm minutes", "x"), ("Alarm callsigns", "/x")],
            );
            app.look(|s| s.open_alarm(0));
            typed(
                &mut app,
                &[("Alarm minutes", "x"), ("Alarm callsigns", "/x")],
            );
            let line = "DX de Q2XYZ: 14025.0 Q1ABC CW";
            typed(&mut app, &[("Alarm test line", line)]);
            app.look(|s| s.try_typed_line());
            app.look(|s| s.open_alarms());
            app.wait(0.5);
            let mut missed = app.look(|_| tests::missed());
            // The same as in everywhere.rs: names are no words.
            let small = |w: &str| w.len() > 3 && w.chars().all(|c| c.is_ascii_lowercase());
            missed.retain(|t| t.split(' ').any(small) && !SAME.iter().any(|s| t.starts_with(s)));
            missed.sort();
            missed.dedup();
            assert!(missed.is_empty(), "{language}, {device:?}: {missed:#?}");
        }
    }
}
