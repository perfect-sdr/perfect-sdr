// SPDX-License-Identifier: MPL-2.0

//! Speaks as rotctld of Hamlib does, after its manual page: one line for each command, and two kinds of answers.

use std::fmt::Write as _;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use perfect_sdr_wait::arrives;

use super::{Refusal, Shared, WAIT};

/// More of them at once are no real programs. The one that was silent for the longest time has to go then.
const GUESTS: usize = 16;
/// No command is longer.
const LINE: usize = 512;
/// How far "move" turns, in degrees. It means to turn until a stop, which the rotator may never hear.
const STEP: f64 = 10.0;

/// The codes of Hamlib.
const DONE: i32 = 0;
const WRONG_VALUE: i32 = -1;
/// What Hamlib says about a controller that does not answer.
const NO_ROTATOR: i32 = -6;
const NOT_AVAILABLE: i32 = -11;

/// Another program that is connected.
struct Guest {
    stream: TcpStream,
    heard: Mutex<Instant>,
    gone: AtomicBool,
}

impl Guest {
    fn heard(&self) -> Instant {
        *self.heard.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn close(&self) {
        self.gone.store(true, Ordering::Relaxed);
        let _ = self.stream.shutdown(Shutdown::Both);
    }
}

pub fn serve(listener: &TcpListener, shared: &Arc<Shared>) {
    let mut guests = Vec::new();
    while !shared.ends() {
        if arrives(listener, WAIT).is_err() {
            continue;
        }
        let Ok((stream, _)) = listener.accept() else {
            // Such as too many open files, which does not get better by hurrying.
            std::thread::sleep(WAIT);
            continue;
        };
        // On some systems it has this from the listener.
        let ready = stream
            .set_nonblocking(false)
            .and_then(|()| stream.set_nodelay(true))
            .and_then(|()| stream.set_write_timeout(Some(Duration::from_secs(2))));
        if ready.is_err() {
            continue;
        }
        guests.retain(|(guest, _): &(Arc<Guest>, _)| !guest.gone.load(Ordering::Relaxed));
        if guests.len() >= GUESTS
            && let Some(oldest) = (0..guests.len()).min_by_key(|i| guests[*i].0.heard())
        {
            guests.swap_remove(oldest).0.close();
        }
        let guest = Arc::new(Guest {
            stream,
            heard: Mutex::new(Instant::now()),
            gone: AtomicBool::new(false),
        });
        let (own, board) = (guest.clone(), shared.clone());
        let thread = std::thread::spawn(move || {
            talk(&own, &board);
            own.close();
        });
        guests.push((guest, thread));
    }
    for (guest, _) in &guests {
        guest.close();
    }
    for (_, thread) in guests {
        let _ = thread.join();
    }
}

fn talk(guest: &Guest, shared: &Shared) {
    let mut stream = &guest.stream;
    let mut line = Vec::new();
    let mut part = [0; 1024];
    while !guest.gone.load(Ordering::Relaxed) && !shared.ends() {
        if arrives(stream, WAIT).is_err() {
            continue;
        }
        let count = match stream.read(&mut part) {
            Ok(0) | Err(_) => return,
            Ok(count) => count,
        };
        *guest.heard.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
        for &byte in &part[..count] {
            if byte != b'\n' {
                // One more than allowed shows later that it was too long.
                if line.len() <= LINE {
                    line.push(byte);
                }
                continue;
            }
            let (answer, goes_on) = match line.len() > LINE {
                true => (format!("RPRT {WRONG_VALUE}\n"), true),
                false => obey(&String::from_utf8_lossy(&line), shared),
            };
            line.clear();
            if stream.write_all(answer.as_bytes()).is_err() || !goes_on {
                return;
            }
        }
    }
}

/// What a command has to say: names and values, and a code.
type Said = (Vec<(&'static str, String)>, i32);

/// Does what one line says. Returns the answer and whether the connection goes on.
fn obey(line: &str, shared: &Shared) -> (String, bool) {
    let mut answer = String::new();
    // A web page can make a browser send something here, with commands in it.
    if line.trim_end().ends_with("HTTP/1.1") || line.trim_end().ends_with("HTTP/1.0") {
        return (answer, false);
    }
    let mut rest = line.trim();
    while let Some(first) = rest.chars().next() {
        if first == '#' {
            break;
        }
        // With a mark in front the answer has names, and the mark or a new line between its parts.
        let mark = first.is_ascii_punctuation() && !"\\?_".contains(first);
        if mark {
            rest = rest[1..].trim_start();
        }
        let (name, behind) = match rest.strip_prefix('\\') {
            Some(long) => long.split_at(long.find(char::is_whitespace).unwrap_or(long.len())),
            None => {
                let end = rest.chars().next().map_or(0, char::len_utf8);
                rest.split_at(end)
            }
        };
        let (name, count) = match name {
            "p" | "get_pos" => ("get_pos", 0),
            "P" | "set_pos" => ("set_pos", 2),
            "S" | "stop" => ("stop", 0),
            "K" | "park" => ("park", 0),
            "M" | "move" => ("move", 2),
            "R" | "reset" => ("reset", 1),
            "C" | "set_conf" => ("set_conf", 2),
            "_" | "get_info" => ("get_info", 0),
            "s" | "get_status" => ("get_status", 0),
            "1" | "dump_caps" => ("dump_caps", 0),
            "dump_state" => ("dump_state", 0),
            "q" | "Q" => return (answer, false),
            // How many values belong to it is not known, so they are taken for the rest of the line.
            other => (other, usize::MAX),
        };
        rest = behind.trim_start();
        let mut values = Vec::new();
        while values.len() < count && !rest.is_empty() {
            let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
            values.push(&rest[..end]);
            rest = rest[end..].trim_start();
        }
        let (parts, code) = match count == usize::MAX || values.len() == count {
            true => act(name, &values, shared),
            false => (Vec::new(), WRONG_VALUE),
        };
        let separator = match first {
            '+' => '\n',
            other => other,
        };
        // Writing to a text cannot fail.
        if mark {
            let _ = write!(answer, "{name}:");
            for value in &values {
                let _ = write!(answer, " {value}");
            }
            answer.push(separator);
        }
        let quiet = code == DONE && !parts.is_empty();
        for (key, value) in parts {
            match mark && !key.is_empty() {
                true => {
                    let _ = write!(answer, "{key}: {value}{separator}");
                }
                false => {
                    answer += &value;
                    answer.push(if mark { separator } else { '\n' });
                }
            }
        }
        if mark || !quiet || name == "dump_caps" {
            let _ = writeln!(answer, "RPRT {code}");
        }
    }
    (answer, true)
}

fn act(name: &str, values: &[&str], shared: &Shared) -> Said {
    let mut board = shared.board();
    let taken = |result: Result<(), Refusal>| match result {
        Ok(()) => DONE,
        Err(Refusal::NoDirection) => WRONG_VALUE,
        Err(Refusal::NoRotator) => NO_ROTATOR,
    };
    // In some languages the numbers have a comma.
    let number = |at: usize| values[at].replace(',', ".").parse::<f64>().ok();
    let code = match name {
        "get_pos" => match board.seen.position {
            Some((azimuth, elevation)) => {
                let said = vec![
                    ("Azimuth", format!("{azimuth:.2}")),
                    ("Elevation", format!("{elevation:.2}")),
                ];
                return (said, DONE);
            }
            None => NO_ROTATOR,
        },
        "set_pos" => match (number(0), number(1)) {
            (Some(azimuth), Some(elevation)) => taken(board.turn(Some(azimuth), Some(elevation))),
            _ => WRONG_VALUE,
        },
        "move" => {
            // Up, down, left and right. The speed is the business of the controller.
            let step = match values[0] {
                "2" => Some((0.0, STEP)),
                "4" => Some((0.0, -STEP)),
                "8" => Some((-STEP, 0.0)),
                "16" => Some((STEP, 0.0)),
                _ => None,
            };
            let speed = values[1].parse::<i32>();
            match (step, board.seen.position) {
                (Some(_), _) if !speed.is_ok_and(|s| s == -1 || (1..=100).contains(&s)) => {
                    WRONG_VALUE
                }
                (Some((across, 0.0)), Some((azimuth, _))) => {
                    taken(board.turn(Some((azimuth + across).rem_euclid(360.0)), None))
                }
                (Some((_, up)), Some((azimuth, elevation))) => {
                    let up = (elevation + up).clamp(0.0, 90.0);
                    taken(board.turn(Some(azimuth), Some(up)))
                }
                (Some(_), None) => NO_ROTATOR,
                (None, _) => WRONG_VALUE,
            }
        }
        "stop" => {
            board.stop();
            DONE
        }
        "park" => taken(board.park()),
        "get_info" => return (vec![("Info", "Perfect SDR".into())], DONE),
        "get_status" => {
            let status = if board.seen.moving { "MOVING" } else { "" };
            return (vec![("Status", status.into())], DONE);
        }
        "dump_caps" => {
            let said = [
                ("Model name", "Perfect SDR"),
                ("Rot type", "Az-El"),
                ("Min Azimuth", "-180.00"),
                ("Max Azimuth", "450.00"),
                ("Min Elevation", "-90.00"),
                ("Max Elevation", "180.00"),
                ("Can set Conf", "N"),
                ("Can set Position", "Y"),
                ("Can get Position", "Y"),
                ("Can Stop", "Y"),
                ("Can Park", "Y"),
                ("Can Reset", "N"),
                ("Can Move", "Y"),
                ("Can get Info", "Y"),
                ("Can get Status", "Y"),
            ];
            let said = said.map(|(key, value)| ("", format!("{key}: {value}")));
            return (said.into(), DONE);
        }
        "dump_state" => {
            // The version of the protocol and the number of the model come first, for "NET rotctl" of Hamlib.
            let said = [
                ("rotctld Protocol Ver", "1"),
                ("Rotor Model", "2"),
                ("", "min_az=-180.000000"),
                ("", "max_az=450.000000"),
                ("", "min_el=-90.000000"),
                ("", "max_el=180.000000"),
                ("", "south_zero=0"),
                ("", "rot_type=AzEl"),
                ("", "done"),
            ];
            return (said.map(|(k, v)| (k, v.into())).into(), DONE);
        }
        // There is no setting that another program could change.
        "set_conf" => WRONG_VALUE,
        _ => NOT_AVAILABLE,
    };
    (Vec::new(), code)
}
