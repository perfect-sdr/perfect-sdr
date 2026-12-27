// SPDX-License-Identifier: MPL-2.0

//! Takes the messages that PstRotator takes, as the chapter "UDP Interface" of its manual describes them, and those of
//! N1MM Logger+ to a program for rotators, as "Rotator UDP Packet Information" of its manual does.

use std::net::{SocketAddr, UdpSocket};

use perfect_sdr_wait::arrives;

use super::{Board, Shared, WAIT};

pub fn serve(socket: &UdpSocket, back: u16, shared: &Shared) {
    let mut bytes = [0; 2048];
    while !shared.ends() {
        if arrives(socket, WAIT).is_err() {
            continue;
        }
        let (count, from) = match socket.recv_from(&mut bytes) {
            Ok(come) => come,
            // On Windows this tells that nobody has read an answer, or that a message was too long.
            Err(_) => {
                std::thread::sleep(std::time::Duration::from_millis(1));
                continue;
            }
        };
        let text = String::from_utf8_lossy(&bytes[..count]);
        for answer in obey(&text, &mut shared.board()) {
            // The answer goes to the port behind this one, whichever the question came from.
            let _ = socket.send_to(answer.as_bytes(), SocketAddr::new(from.ip(), back));
        }
    }
}

/// What is between the first `<name>` and the `</name>` after it, and what follows.
fn inside<'a>(text: &'a str, name: &str) -> Option<(&'a str, &'a str)> {
    let (_, rest) = text.split_once(&format!("<{name}>"))?;
    rest.split_once(&format!("</{name}>"))
}

fn number(text: &str) -> Option<f64> {
    text.trim().replace(',', ".").parse().ok()
}

/// Does what one message says and returns the answers.
fn obey(text: &str, board: &mut Board) -> Vec<String> {
    let mut answers = Vec::new();
    if let Some((content, _)) = inside(text, "N1MMRotor") {
        logger(content, board);
    }
    let mut rest = text;
    while let Some((content, behind)) = inside(rest, "PST") {
        commands(content, board, &mut answers);
        rest = behind;
    }
    answers
}

fn logger(content: &str, board: &mut Board) {
    if content.contains("<stop>") {
        return board.stop();
    }
    let value = |name| inside(content, name).map(|(value, _)| number(value));
    // The antenna looks this much further than the rotator.
    let offset = value("offset").unwrap_or(Some(0.0));
    if let (Some(Some(azimuth)), Some(offset)) = (value("goazi"), offset)
        && (0.0..=450.0).contains(&azimuth)
        && offset.abs() <= 360.0
    {
        // Without a rotator there is nobody to tell.
        let _ = board.turn(Some((azimuth - offset).rem_euclid(360.0)), None);
    }
}

/// Several commands can be in one message, and are done one after the other.
fn commands(content: &str, board: &mut Board, answers: &mut Vec<String>) {
    let mut rest = content.trim();
    // Both axes of one message are one turn.
    let mut aim = (None, None);
    let mut wrong = false;
    while !rest.is_empty() {
        let Some(tag) = rest.strip_prefix('<') else {
            // A question, which has no brackets.
            let (question, behind) = match rest.split_once('?') {
                Some((name, behind)) if !name.contains('<') => (name.trim(), behind),
                _ => match rest.find('<') {
                    Some(next) => ("", &rest[next..]),
                    None => return finish(aim, wrong, board),
                },
            };
            answers.extend(answer(question, board));
            rest = behind.trim_start();
            continue;
        };
        let Some((name, behind)) = tag.split_once('>') else {
            break;
        };
        let Some((value, behind)) = behind.split_once(&format!("</{name}>")) else {
            rest = behind.trim_start();
            continue;
        };
        rest = behind.trim_start();
        match name {
            "AZIMUTH" => {
                aim.0 = number(value);
                wrong |= aim.0.is_none();
            }
            "ELEVATION" => {
                aim.1 = number(value);
                wrong |= aim.1.is_none();
            }
            "STOP" | "PARK" if value.trim() != "0" => {
                (aim, wrong) = ((None, None), false);
                board.stop();
                if name == "PARK" {
                    let _ = board.park();
                }
            }
            // Tracking, antennas and the like are not the business of a rotator.
            _ => {}
        }
    }
    finish(aim, wrong, board);
}

/// Half of a direction is worse than none.
fn finish(aim: (Option<f64>, Option<f64>), wrong: bool, board: &mut Board) {
    if !wrong && aim != (None, None) {
        let _ = board.turn(aim.0, aim.1);
    }
}

fn answer(question: &str, board: &Board) -> Option<String> {
    let (azimuth, elevation) = board.seen.position?;
    let value = match question {
        "AZ" => azimuth,
        "EL" => elevation,
        "TGA" => board.target.map_or(azimuth, |t| t.0),
        _ => return None,
    };
    // Whole degrees as in the manual, and more only where there is more.
    let value = (value * 10.0).round() / 10.0;
    Some(format!("{question}:{value}\r"))
}
