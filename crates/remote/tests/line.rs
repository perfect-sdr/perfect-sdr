// SPDX-License-Identifier: MPL-2.0

//! A door and whoever comes to it, over the network of this computer.

use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use perfect_sdr_remote::{
    About, Door, Link, Message, Report, Rights, Tag, User, Waiting, Wave, dial, knock,
};

const PASSWORD: &str = "abcd-efgh-ijkm";

fn about(name: &str) -> About {
    About {
        name: name.into(),
        version: "1.0".into(),
        ..Default::default()
    }
}

/// Somebody whom the owner has let in.
fn anna() -> Option<User> {
    static ANNA: OnceLock<User> = OnceLock::new();
    let rights = Rights {
        transmits: false,
        ..Rights::default()
    };
    Some(
        ANNA.get_or_init(|| User::new("Anna", rights).unwrap())
            .clone(),
    )
}

fn door() -> (Door, String) {
    let door = Door::open(
        (Ipv4Addr::LOCALHOST, 0).into(),
        PASSWORD,
        about("Shack"),
        false,
        Arc::new(|tag: &Tag| anna().filter(|a| a.tag() == *tag)),
    )
    .unwrap();
    let address = format!("station://{}", door.address());
    (door, address)
}

fn meet() -> (Door, Link, Link) {
    let (door, address) = door();
    let (app, station) = dial(&address, PASSWORD, about("Phone")).unwrap();
    assert_eq!(station, about("Shack"));
    let (guest, who) = door.next(Duration::from_secs(5)).unwrap();
    assert_eq!(who, about("Phone"));
    (door, app, guest)
}

fn failure(address: &str, password: &str) -> std::io::Error {
    match dial(address, password, about("Phone")) {
        Ok(_) => panic!("came in with {password}"),
        Err(e) => e,
    }
}

#[test]
fn others_have_a_code_of_their_own() {
    let (door, address) = door();
    let anna = anna().unwrap();
    // Nobody gives rights to themselves.
    let claims = About {
        user: String::new(),
        rights: Rights::default(),
        ..about("Phone")
    };
    let (_app, station) = dial(&address, &anna.code(), claims).unwrap();
    assert_eq!(
        (station.user.as_str(), station.rights),
        ("Anna", anna.rights)
    );
    let (_guest, who) = door.next(Duration::from_secs(5)).unwrap();
    assert_eq!((who.user.as_str(), who.rights), ("Anna", anna.rights));
    // A wrong name and a wrong password look the same.
    let other = anna.code().replace("Anna", "Bob");
    let wrong = User::new("Anna", anna.rights).unwrap().code();
    for code in [&other, &wrong, &anna.password] {
        let why = failure(&address, code);
        assert_eq!(why.kind(), ErrorKind::PermissionDenied);
        assert!(why.to_string().contains("password"), "{why}");
    }
}

#[test]
fn both_hear_each_other() {
    let (_door, mut app, mut station) = meet();
    app.say(Message::Goodbye("one".into()));
    app.say(Message::Goodbye("two".into()));
    station.say(Message::Goodbye("three".into()));
    assert_eq!(station.hear().unwrap(), Message::Goodbye("one".into()));
    assert_eq!(station.hear().unwrap(), Message::Goodbye("two".into()));
    assert_eq!(app.hear().unwrap(), Message::Goodbye("three".into()));
}

/// Otherwise the one who was sent away would come back by itself and send the other away.
#[test]
fn the_last_word_is_heard() {
    let (door, address) = door();
    for i in 0..300 {
        let (mut app, _) = dial(&address, PASSWORD, about("Phone")).unwrap();
        let (mut guest, _) = door.next(Duration::from_secs(5)).unwrap();
        let mouth = guest.mouth();
        let listens = std::thread::spawn(move || while guest.hear().is_ok() {});
        // The other side is not quiet meanwhile.
        app.say(Message::Goodbye("me too".into()));
        mouth.say(Message::Goodbye("the last word".into()));
        let start = Instant::now();
        let ends = std::thread::spawn(move || mouth.close_gently());
        let heard = app.hear();
        assert!(
            matches!(&heard, Ok(Message::Goodbye(why)) if why == "the last word"),
            "{i}: {heard:?}"
        );
        drop(app);
        ends.join().unwrap();
        listens.join().unwrap();
        assert!(start.elapsed() < Duration::from_millis(900), "{i}");
    }
}

#[test]
fn a_quiet_line_stays_open_and_a_closed_one_is_noticed() {
    let (_door, mut app, station) = meet();
    // Longer than a dead line is waited for.
    let late = station.mouth();
    let talk = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(6));
        late.say(Message::Goodbye("still here".into()));
    });
    assert_eq!(app.hear().unwrap(), Message::Goodbye("still here".into()));
    talk.join().unwrap();
    drop(station);
    let error = app.hear().unwrap_err();
    assert!(error.to_string().contains("broken"), "{error}");
    assert!(app.mouth().is_dead());
}

#[test]
fn a_wrong_password_stays_outside() {
    let (door, address) = door();
    let error = failure(&address, "abcd-efgh-ijkn");
    assert_eq!(error.kind(), ErrorKind::PermissionDenied);
    assert!(error.to_string().contains("password"), "{error}");
    assert_eq!(failure(&address, " ").kind(), ErrorKind::PermissionDenied);
    assert!(door.next(Duration::from_millis(100)).is_none());
    // The right one still comes in, until there were too many wrong ones.
    let (link, _) = dial(&address, PASSWORD, about("Phone")).unwrap();
    drop(link);
    let _ = door.next(Duration::from_secs(5)).unwrap();
    for _ in 0..5 {
        failure(&address, "wrong password");
    }
    let error = failure(&address, PASSWORD);
    assert!(error.to_string().contains("too many"), "{error}");
}

#[test]
fn nobody_else_gets_an_answer() {
    let (_door, address) = door();
    let address = address.trim_start_matches("station://");
    let mut browser = TcpStream::connect(address).unwrap();
    browser.write_all(b"GET / HTTP/1.1\r\n\r\n").unwrap();
    let mut answer = Vec::new();
    let _ = browser.read_to_end(&mut answer);
    assert!(answer.is_empty(), "{answer:?}");
    let mut newer = TcpStream::connect(address).unwrap();
    newer.write_all(b"PSDRrem\x07").unwrap();
    newer.read_to_end(&mut answer).unwrap();
    assert_eq!(answer, [3]);
}

#[test]
fn says_what_is_wrong_with_an_address() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("station://{}", listener.local_addr().unwrap());
    let other = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let _ = stream.write_all(b"RTL0\0\0\0\x05\0\0\0\x1d");
    });
    let error = failure(&address, PASSWORD);
    assert!(error.to_string().contains("no remote station"), "{error}");
    other.join().unwrap();
    let error = failure(&address, PASSWORD);
    assert_eq!(error.kind(), ErrorKind::ConnectionRefused);
    assert!(error.to_string().contains("no remote station runs"));
}

/// Somebody who listens on the way and changes one bit.
#[test]
fn a_changed_message_ends_the_line() {
    let (door, address) = door();
    let station = address.trim_start_matches("station://").to_string();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let middle = format!("station://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let (app, _) = listener.accept().unwrap();
        let there = TcpStream::connect(station).unwrap();
        let (mut from_app, mut to_station) = (app.try_clone().unwrap(), there.try_clone().unwrap());
        std::thread::spawn(move || std::io::copy(&mut from_app, &mut to_station));
        let (mut from_station, mut to_app) = (there, app);
        let mut seen = 0;
        let mut bytes = [0; 4096];
        while let Ok(count @ 1..) = from_station.read(&mut bytes) {
            // Long after the greeting.
            if seen < 2_000 && seen + count >= 2_000 {
                bytes[2_000 - seen - 1] ^= 4;
            }
            seen += count;
            if to_app.write_all(&bytes[..count]).is_err() {
                break;
            }
        }
    });
    let (mut app, _) = dial(&middle, PASSWORD, about("Phone")).unwrap();
    let (guest, _) = door.next(Duration::from_secs(5)).unwrap();
    for _ in 0..200 {
        guest.say(Message::Goodbye("a message".into()));
    }
    let error = loop {
        match app.hear() {
            Ok(message) => assert_eq!(message, Message::Goodbye("a message".into())),
            Err(e) => break e,
        }
    };
    assert_eq!(error.kind(), ErrorKind::InvalidData, "{error}");
}

/// What nobody fetches must not pile up, and what is important still arrives.
#[test]
fn a_slow_network_loses_sound_but_no_orders() {
    let (_door, mut app, station) = meet();
    let sound = Message::Sound(Report {
        level_db: -50.0,
        open: true,
        wave: Wave::Plain(vec![1; 48_000]),
    });
    let start = Instant::now();
    // Sound may wait for two seconds, and after five without a reader the line would end.
    while start.elapsed() < Duration::from_millis(3_500) {
        for _ in 0..5 {
            station.say(sound.clone());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    station.say(Message::Goodbye("an order".into()));
    let mut heard = 0;
    while app.hear().unwrap() != Message::Goodbye("an order".into()) {
        heard += 1;
    }
    let dropped = station.mouth().dropped();
    // A busy computer says much less in the same time, so the number may be small.
    assert!(dropped > 10, "{dropped} left out, {heard} heard");
}

/// A door where new devices can ask the owner.
fn door_with(waiting: &Arc<Waiting>) -> (Door, String) {
    let door = Door::open_with(
        (Ipv4Addr::LOCALHOST, 0).into(),
        PASSWORD,
        about("Shack"),
        false,
        Arc::new(|_: &Tag| None),
        Some(waiting.clone()),
    )
    .unwrap();
    let address = format!("station://{}", door.address());
    (door, address)
}

/// Looks as a device of the owner does, until somebody waits.
fn waits(waiting: &Waiting) -> perfect_sdr_remote::Knock {
    let start = Instant::now();
    loop {
        if let Some(knock) = waiting.list().pop() {
            return knock;
        }
        assert!(start.elapsed() < Duration::from_secs(10), "nobody waits");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_new_device_gets_in_when_the_owner_says_yes() {
    let waiting = Arc::<Waiting>::default();
    let (_door, address) = door_with(&waiting);
    // Nobody of the owner is there.
    let nobody = knock(&address, about("Phone"), None).err().unwrap();
    assert_eq!(nobody.kind(), ErrorKind::PermissionDenied, "{nobody}");
    assert!(nobody.to_string().contains("no device of the owner"));

    waiting.list();
    let knocking = knock(&address, about("Phone"), None).unwrap();
    let shown = knocking.code().to_string();
    assert_eq!(shown.len(), 7, "{shown}");
    let seen = waits(&waiting);
    assert_eq!(
        (seen.name.as_str(), seen.from.as_str()),
        ("Phone", "127.0.0.1")
    );
    // Both see the same digits, because nobody is between them.
    assert_eq!(seen.code, shown);
    // A second one from the same address has to wait for its turn.
    let second = knock(&address, about("Tablet"), None).unwrap();
    let busy = second.wait().unwrap_err();
    assert!(busy.to_string().contains("Another device"), "{busy}");

    let user = User::new("Phone", Rights::default()).unwrap();
    assert!(waiting.decide(seen.id, Some(user.code())));
    assert_eq!(knocking.wait().unwrap(), user.code());
    assert!(waiting.list().is_empty());
}

#[test]
fn a_device_that_the_owner_refuses_or_that_goes_away_stays_outside() {
    let waiting = Arc::<Waiting>::default();
    let (_door, address) = door_with(&waiting);
    waiting.list();
    let knocking = knock(&address, about("Phone"), None).unwrap();
    let seen = waits(&waiting);
    assert!(waiting.decide(seen.id, None));
    let refused = knocking.wait().unwrap_err();
    assert_eq!(refused.kind(), ErrorKind::PermissionDenied);
    assert!(refused.to_string().contains("did not let"), "{refused}");

    // It gives up, and the owner is not asked any longer.
    let knocking = knock(&address, about("Phone"), None).unwrap();
    waits(&waiting);
    let line = knocking.line().unwrap();
    line.shutdown(std::net::Shutdown::Both).unwrap();
    assert!(knocking.wait().is_err());
    let start = Instant::now();
    while !waiting.list().is_empty() {
        assert!(start.elapsed() < Duration::from_secs(10), "it still waits");
        std::thread::sleep(Duration::from_millis(50));
    }
    // A door without this says so, as an older station does in its own words.
    let (_door, address) = door();
    assert!(knock(&address, about("Phone"), None).is_err());
}

#[test]
fn somebody_who_does_not_keep_the_promise_is_not_shown_to_the_owner() {
    let waiting = Arc::<Waiting>::default();
    let (door, _) = door_with(&waiting);
    waiting.list();
    let mut stream = TcpStream::connect(door.address()).unwrap();
    stream.write_all(b"PSDRrem\x03").unwrap();
    stream.write_all(&[7; 32]).unwrap();
    let mut answer = [0; 34];
    stream.read_exact(&mut answer).unwrap();
    assert_eq!(answer[0], 0);
    // Another part than the one that was promised.
    stream.write_all(&answer[1..]).unwrap();
    let mut rest = Vec::new();
    let _ = stream.read_to_end(&mut rest);
    assert!(rest.is_empty());
    assert!(waiting.list().is_empty());
}
