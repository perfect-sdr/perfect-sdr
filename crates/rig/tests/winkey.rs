// SPDX-License-Identifier: MPL-2.0

//! A made-up WinKeyer behind a serial port on the network. It checks that every command is one of the manual, and sends
//! in no time.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use perfect_sdr_rig::{
    Connection, Fsk, KeyerStatus, MorseStyle, WinKeyer, WinKeyerPlace, WinKeyerSettings,
};
use perfect_sdr_wait::arrives;

#[derive(Default)]
struct Seen {
    commands: Vec<Vec<u8>>,
    /// Text, with merged letters in brackets.
    text: String,
    is_open: bool,
}

type Seat = Arc<Mutex<Seen>>;

/// How many bytes follow a command.
fn follow(command: u8, admin: Option<u8>) -> usize {
    match (command, admin) {
        (0, None) => 1,
        (0, Some(19)) => 3,
        (0, Some(4 | 14 | 15 | 22 | 25)) => 2,
        (0, Some(_)) => 1,
        (0x04 | 0x1b, _) => 2,
        (0x05, _) => 3,
        (0x0f, _) => 15,
        (0x07 | 0x08 | 0x0a | 0x13 | 0x15 | 0x1e | 0x1f, _) => 0,
        _ => 1,
    }
}

/// `dot` is how long each letter takes. What is put into the pipe comes out of the keyer.
fn device(version: u8, letter: Duration) -> (String, Seat, Sender<u8>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let seat = Seat::default();
    let (seen, (pipe, out)) = (seat.clone(), channel::<u8>());
    std::thread::spawn(move || {
        while let Ok((mut socket, _)) = listener.accept() {
            serve(&mut socket, version, letter, &seen, &out);
        }
    });
    (address, seat, pipe)
}

fn serve(
    socket: &mut std::net::TcpStream,
    version: u8,
    letter: Duration,
    seen: &Seat,
    out: &Receiver<u8>,
) {
    let (mut rest, mut waiting) = (Vec::<u8>::new(), std::collections::VecDeque::<u8>::new());
    let (mut next, mut status) = (Instant::now(), 0xc0u8);
    loop {
        let mut buffer = [0; 256];
        if arrives(socket, Duration::from_millis(2)).is_ok() {
            match socket.read(&mut buffer) {
                Ok(count @ 1..) => rest.extend(&buffer[..count]),
                _ => return,
            }
        }
        let mut say: Vec<u8> = out.try_iter().collect();
        let mut seen = seen.lock().unwrap();
        while let Some(&first) = rest.first() {
            let length = match first {
                0..0x20 => 1 + follow(first, rest.get(1).copied()),
                _ => 1,
            };
            if rest.len() < length {
                break;
            }
            let command: Vec<u8> = rest.drain(..length).collect();
            match command.as_slice() {
                [0, 2] => {
                    seen.is_open = true;
                    say.push(version);
                }
                [0, 3] => (seen.is_open, status) = (false, 0xc0),
                [0, ..] | [0x13] => {}
                // Without a program it takes nothing else.
                _ if !seen.is_open => continue,
                [0x0a] => waiting.clear(),
                [0x1b, a, b] => {
                    seen.text += &format!("<{}{}>", *a as char, *b as char);
                    waiting.push_back(*a);
                    continue;
                }
                [letter @ 0x20..=0xff] => {
                    seen.text.push(*letter as char);
                    waiting.push_back(*letter);
                    continue;
                }
                _ => {}
            }
            seen.commands.push(command);
        }
        if let Some(sent) = waiting.front().copied().filter(|_| Instant::now() >= next) {
            waiting.pop_front();
            next = Instant::now() + letter;
            say.push(sent);
        }
        let now = 0xc0 | u8::from(!waiting.is_empty()) << 2 | u8::from(waiting.len() > 21);
        if seen.is_open && now != status {
            status = now;
            say.push(now);
        }
        if !say.is_empty() && socket.write_all(&say).is_err() {
            return;
        }
    }
}

fn connected(version: u8, letter: u64) -> (WinKeyer, Seat, Sender<u8>) {
    let (address, seat, pipe) = device(version, Duration::from_millis(letter));
    let place = WinKeyerPlace::Network(address);
    let keyer = WinKeyer::connect(place, WinKeyerSettings::default());
    until(&keyer, |s| s.connection == Connection::Connected);
    assert_eq!(keyer.status().version, Some(version));
    (keyer, seat, pipe)
}

#[track_caller]
fn until(keyer: &WinKeyer, mut done: impl FnMut(&KeyerStatus) -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !done(&keyer.status()) {
        assert!(Instant::now() < end, "{:?}", keyer.status());
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn has(seat: &Seat, command: &[u8]) -> bool {
    seat.lock().unwrap().commands.iter().any(|c| c == command)
}

/// Waits for what the app has sent: a slow computer reads it a little later.
#[track_caller]
fn gets<T: PartialEq + std::fmt::Debug>(seat: &Seat, wanted: T, read: impl Fn(&Seen) -> T) {
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        let now = read(&seat.lock().unwrap());
        if now == wanted {
            return;
        }
        assert!(Instant::now() < end, "{now:?} instead of {wanted:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[track_caller]
fn hears(seat: &Seat, command: &[u8]) {
    let end = Instant::now() + Duration::from_secs(5);
    while !has(seat, command) {
        assert!(Instant::now() < end, "{command:x?} did not come");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn all_three_versions_send_a_text() {
    for version in [10, 23, 31] {
        let (keyer, seat, _pipe) = connected(version, 10);
        // Only the first one needs its clock to be set, and only the last one has more functions.
        assert_eq!(has(&seat, &[0, 0]), version == 10);
        assert_eq!(has(&seat, &[0, 20]), version == 31);
        assert!(keyer.send_morse("E").is_err(), "nobody has allowed it");
        keyer.allow_sending(true);
        let text = "CQ CQ DE Q1ABC Q1ABC <SK> E: 599 599 AND A LONG TEXT AFTER IT";
        keyer.send_morse(text).unwrap();
        assert!(keyer.status().sending);
        until(&keyer, |s| !s.sending);
        gets(&seat, text.replace(':', "<OS>"), |s| s.text.clone());
        assert!(keyer.status().echo.starts_with("CQ CQ DE Q1ABC"));
        assert_eq!(keyer.status().left, 0);
        drop(keyer);
        let end = Instant::now() + Duration::from_secs(5);
        while seat.lock().unwrap().is_open {
            assert!(Instant::now() < end, "nobody has said goodbye");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

#[test]
fn changes_are_told_while_it_sends_and_only_once() {
    let (keyer, seat, _pipe) = connected(23, 100);
    hears(&seat, &[0x02, 20]);
    keyer.allow_sending(true);
    keyer.send_morse("PARIS PARIS PARIS").unwrap();
    let count = seat.lock().unwrap().commands.len();
    keyer.set(WinKeyerSettings {
        style: MorseStyle {
            speed: 28.0,
            ..Default::default()
        },
        ..Default::default()
    });
    hears(&seat, &[0x02, 28]);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(seat.lock().unwrap().commands.len(), count + 1);
}

#[test]
fn a_stop_ends_it_and_little_was_handed_over() {
    let (keyer, seat, _pipe) = connected(23, 200);
    keyer.allow_sending(true);
    keyer.send_morse(&"PARIS ".repeat(20)).unwrap();
    until(&keyer, |s| s.left < 119);
    assert!(seat.lock().unwrap().text.len() < 20);
    let before = seat.lock().unwrap().commands.len();
    keyer.stop();
    until(&keyer, |s| !s.sending);
    gets(&seat, Some(vec![0x0a]), |s| s.commands.get(before).cloned());

    // It may only hold the key for a while.
    keyer.key(true).unwrap();
    hears(&seat, &[0x0b, 1]);
    assert!(keyer.status().sending);
    let before = seat.lock().unwrap().commands.len();
    keyer.set_longest(Duration::from_millis(100));
    until(&keyer, |s| !s.sending);
    gets(&seat, vec![vec![0x0a], vec![0x0b, 0]], |s| {
        s.commands[before..].to_vec()
    });
    assert!(keyer.take_problem().is_some());
}

#[test]
fn a_program_that_hangs_does_not_send_for_ever() {
    let (keyer, seat, _pipe) = connected(23, 300);
    keyer.allow_sending(true);
    keyer.send_morse(&"PARIS ".repeat(20)).unwrap();
    std::thread::sleep(Duration::from_secs(6));
    let commands = seat.lock().unwrap().commands.clone();
    assert_eq!(commands[commands.len() - 2], [0x0a]);
}

#[test]
fn the_paddle_and_the_knob_are_heard() {
    let (keyer, _seat, pipe) = connected(23, 100);
    // The knob at 5 + 17 words per minute.
    pipe.send(0x80 | 17).unwrap();
    until(&keyer, |s| s.knob == Some(22));
    keyer.allow_sending(true);
    keyer.send_morse("PARIS PARIS PARIS PARIS").unwrap();
    pipe.send(0xc2).unwrap();
    let mut problem = None;
    until(&keyer, |s| {
        problem = problem.take().or_else(|| keyer.take_problem());
        problem.is_some() && !s.sending && s.left == 0
    });
    assert!(problem.unwrap().contains("paddle"));
    // The keyer also tells when its own text has ended, and then the paddle is no longer pressed.
    until(&keyer, |s| pipe.send(0xc2).is_ok() && s.breaks_in);
    pipe.send(b'K').unwrap();
    until(&keyer, |s| s.echo.ends_with('K'));
}

#[test]
fn only_a_new_one_keys_teletype() {
    let (keyer, _, _pipe) = connected(23, 10);
    keyer.allow_sending(true);
    assert!(keyer.send_fsk("CQ").is_err());

    let (keyer, seat, _pipe) = connected(31, 10);
    keyer.allow_sending(true);
    keyer.set_fsk(Fsk {
        baud: 75.0,
        idles: true,
        is_reversed: false,
    });
    keyer.stay(true);
    keyer.send_fsk("cq de").unwrap();
    keyer.send_fsk(" q1abc\n").unwrap();
    until(&keyer, |s| s.left == 0);
    assert!(keyer.status().sending);
    assert_eq!(seat.lock().unwrap().text, "[CQ DE Q1ABC}");
    keyer.stay(false);
    until(&keyer, |s| !s.sending);
    gets(&seat, "[CQ DE Q1ABC}]".into(), |s| s.text.clone());
    assert!(has(&seat, &[0, 19, 0b1100_1010, 0b101]));
    // Morse code again.
    keyer.send_morse("K").unwrap();
    hears(&seat, &[0, 19, 0, 0]);
}

#[test]
fn something_else_is_no_winkeyer() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let keyer = WinKeyer::connect(WinKeyerPlace::Network(address), WinKeyerSettings::default());
    until(&keyer, |s| {
        s.connection == Connection::Retrying("no WinKeyer answers".into())
    });
}
