// SPDX-License-Identifier: MPL-2.0

//! Speaks as Rig Control of Ham Radio Deluxe does in the network, for WSJT-X, JTDX, MSHV, loggers and whatever else has
//! "Ham Radio Deluxe" in its list of radios.
//!
//! HRD publishes no description. The words are in its manual, among the commands of its Command Tester. What programs
//! send and get was described in public by those who watched it: a header of 16 bytes and a text in UTF-16 since
//! version 5, and lines that end with CR before that.

use perfect_sdr_rig::{Control, Kind};

use crate::desk::{Desk, Done, No, Vfo};
use crate::hub::Radio;
use crate::modes::Plain::*;
use crate::modes::plain;
use crate::server::Talk;

pub const PORT: u16 = 7809;

const HEAD: usize = 16;
const MAGIC: [u32; 2] = [0x1234_ABCD, 0xABCD_1234];
/// Longer than anything a program has to say.
const LONGEST: usize = 65_536;

/// The only radio there is, by the number HRD gives to each connection.
const CONTEXT: &str = "1";
const MODE: &str = "Mode";
/// The buttons for the key. The second takes the sound of the computer.
const KEYS: [&str; 2] = ["TX", "TX Data"];

#[derive(Default)]
pub struct Hrd {
    heard: Vec<u8>,
}

fn number(bytes: &[u8], at: usize) -> u32 {
    let mut four = [0; 4];
    four.copy_from_slice(&bytes[at..at + 4]);
    u32::from_le_bytes(four)
}

/// A text with its header.
fn wrap(text: &str) -> Vec<u8> {
    let text: Vec<u8> = text
        .encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect();
    let size = (HEAD + text.len()) as u32;
    [size, MAGIC[0], MAGIC[1], 0]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .chain(text)
        .collect()
}

/// The text of a message up to the zero at its end.
fn unwrap(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .take_while(|u| *u != 0)
        .collect();
    String::from_utf16_lossy(&units)
}

impl Talk for Hrd {
    fn hear(&mut self, bytes: &[u8], answer: &mut Vec<u8>, desk: &Desk) -> bool {
        self.heard.extend(bytes);
        loop {
            // The size of a short message is a byte and then zeros. No text has those.
            let is_text =
                self.heard.len() >= 2 && self.heard[1] != 0 && self.heard[0].is_ascii_graphic();
            if is_text && !(self.heard.len() >= 12 && number(&self.heard, 4) == MAGIC[0]) {
                let Some(end) = self.heard.iter().position(|b| b"\r\n".contains(b)) else {
                    return self.heard.len() < LONGEST;
                };
                let line: Vec<u8> = self.heard.drain(..=end).collect();
                if self.heard.first() == Some(&b'\n') {
                    self.heard.remove(0);
                }
                let line = String::from_utf8_lossy(&line[..end]);
                answer.extend(obey(&line, desk).as_bytes());
                answer.push(b'\r');
                continue;
            }
            if self.heard.len() < HEAD {
                return true;
            }
            let size = number(&self.heard, 0) as usize;
            let known = [4, 8].map(|at| number(&self.heard, at)) == MAGIC;
            if !known || !(HEAD..=LONGEST).contains(&size) {
                return false;
            }
            if self.heard.len() < size {
                return true;
            }
            let message: Vec<u8> = self.heard.drain(..size).collect();
            answer.extend(wrap(&obey(&unwrap(&message[HEAD..]), desk)));
        }
    }
}

/// The names in a list are parted by commas.
fn clean(name: &str) -> String {
    name.replace([',', ':', '{', '}', '~'], " ").trim().into()
}

/// The modes as they are offered, each with the name the radio has.
fn modes(radio: &Radio) -> Vec<(String, &str)> {
    let mut all: Vec<(String, &str)> = Vec::new();
    for own in &radio.status.portrait.modes {
        // The names HRD has for most radios, which programs look for.
        let usual = match plain(own) {
            Some(Lsb) => "LSB",
            Some(Usb) => "USB",
            Some(Cw) => "CW",
            Some(CwReversed) => "CW-R",
            Some(Am) => "AM",
            Some(Fm) => "FM",
            Some(Wfm) => "WFM",
            Some(Rtty) => "FSK",
            Some(RttyReversed) => "FSK-R",
            Some(DataLsb) => "DIG-L",
            Some(DataUsb) => "DIG-U",
            Some(DataFm) => "DIG-FM",
            Some(DataAm) | None => own,
        };
        let taken = all.iter().any(|m| m.0 == usual);
        all.push((clean(if taken { own } else { usual }), own));
    }
    all
}

/// The controls of this kind, by the names on their buttons.
fn controls(radio: &Radio, fits: fn(&Kind) -> bool) -> Vec<(String, &Control)> {
    let all = radio.status.portrait.controls.iter();
    all.filter(|c| c.settable && fits(&c.kind) && !["ptt", "mode"].contains(&c.name.as_str()))
        .map(|c| (clean(&c.label), c))
        .collect()
}

fn buttons(radio: &Radio) -> Vec<(String, &Control)> {
    controls(radio, |k| matches!(k, Kind::Switch | Kind::Action))
}

fn dropdowns(radio: &Radio) -> Vec<(String, &Control)> {
    controls(radio, |k| matches!(k, Kind::Choice(_)))
}

fn sliders(radio: &Radio) -> Vec<(String, &Control)> {
    controls(radio, |k| matches!(k, Kind::Level { .. }))
}

fn list(names: impl IntoIterator<Item = String>) -> String {
    names.into_iter().collect::<Vec<_>>().join(",")
}

/// Takes one of these names off the beginning. Programs write it in braces, with `~` for a blank, or just so.
fn take<'a>(rest: &'a str, names: &[String]) -> Option<(usize, &'a str)> {
    let rest = rest.trim_start();
    let same = |text: &str| text.replace('~', " ").trim().to_lowercase();
    if let Some((name, after)) = rest.strip_prefix('{').and_then(|r| r.split_once('}')) {
        let place = names.iter().position(|n| same(n) == same(name))?;
        return Some((place, after));
    }
    let fits = |name: &String| {
        // Every letter is as long in lower case, or the name is not in ASCII and has to be the whole.
        let end = name.len();
        let begin = rest.get(..end)?;
        let after = &rest[end..];
        let whole = after.is_empty() || after.starts_with(' ');
        (whole && same(begin) == same(name)).then_some(after)
    };
    // "TX Data" before "TX".
    let found = names.iter().enumerate();
    let found = found.filter_map(|(i, n)| Some((i, n.len(), fits(n)?)));
    found.max_by_key(|f| f.1).map(|(i, _, after)| (i, after))
}

fn obey(line: &str, desk: &Desk) -> String {
    let mut line = line.trim();
    // The number of the radio it is for.
    if let Some((_, rest)) = line.strip_prefix('[').and_then(|r| r.split_once(']')) {
        line = rest.trim();
    }
    desk.note(line);
    match answer(line, desk) {
        Ok(text) => text,
        // Unknown questions are answered with nothing, what cannot be done with this word.
        Err(_) if line.to_lowercase().starts_with("get ") => String::new(),
        Err(_) => "ERROR".into(),
    }
}

fn answer(line: &str, desk: &Desk) -> Done<String> {
    let mut words = line.splitn(3, ' ');
    let verb = words.next().unwrap_or_default().to_lowercase();
    let what = words.next().unwrap_or_default().to_lowercase();
    let rest = words.next().unwrap_or_default().trim();
    let ok = |done: Done| done.map(|()| "OK".to_string());
    let real = |text: &str| text.trim().parse::<f64>().map_err(|_| No::Wrong);
    if verb == "get" {
        // These are known without a radio.
        match what.as_str() {
            "id" => return Ok("Ham Radio Deluxe".into()),
            "version" => return Ok("v6.2.6.285 b285".into()),
            "context" | "contexts" => return Ok(CONTEXT.into()),
            _ => {}
        }
        let radio = desk.connected()?;
        let name = clean(radio.name());
        // Before the name of a slider stands that of the radio.
        let slider = || {
            let rest = take(rest, std::slice::from_ref(&name)).map_or(rest, |t| t.1);
            let all = sliders(&radio);
            let names: Vec<String> = all.iter().map(|s| s.0.clone()).collect();
            take(rest, &names).map(|t| all[t.0].1).ok_or(No::Missing)
        };
        let whole = |hz: f64| format!("{hz:.0}");
        return Ok(match what.as_str() {
            "radios" => format!("{CONTEXT}:{name}"),
            "radio" => name,
            "vfo-count" => match radio.control("b").is_some() {
                true => "2",
                false => "1",
            }
            .into(),
            "frequency" => whole(desk.frequency(Vfo::A)?),
            "frequencies" => {
                let first = desk.frequency(Vfo::A)?;
                let second = desk.frequency(Vfo::B).unwrap_or(first);
                format!("{first:.0}-{second:.0}")
            }
            "buttons" => {
                let keys = match radio.status.portrait.keys {
                    true => &KEYS[..],
                    false => &[],
                };
                let keys = keys.iter().map(|k| k.to_string());
                list(keys.chain(buttons(&radio).into_iter().map(|b| b.0)))
            }
            "button-select" => {
                if take(rest, &KEYS.map(String::from)).is_some() {
                    return Ok(u8::from(radio.status.sending).to_string());
                }
                let all = buttons(&radio);
                let names: Vec<String> = all.iter().map(|b| b.0.clone()).collect();
                let (place, _) = take(rest, &names).ok_or(No::Missing)?;
                u8::from(radio.is_on(&all[place].1.name)).to_string()
            }
            "dropdowns" => {
                let others = dropdowns(&radio).into_iter().map(|d| d.0);
                list([MODE.to_string()].into_iter().chain(others))
            }
            "dropdown-list" | "dropdown-text" => {
                let texts = what == "dropdown-text";
                let (name, all, now) = dropdown(&radio, rest)?.0;
                match (texts, now) {
                    (false, _) => list(all),
                    (true, Some(now)) => format!("{name}: {}", all.get(now).ok_or(No::Missing)?),
                    (true, None) => format!("{name}: "),
                }
            }
            "sliders" => list(sliders(&radio).into_iter().map(|s| s.0)),
            "slider-range" => match &slider()?.kind {
                Kind::Level { low, high, .. } => format!("{low:.0},{high:.0}"),
                _ => return Err(No::Missing),
            },
            // As a number and as it is shown.
            "slider-pos" => {
                let control = slider()?;
                let value = radio.value(&control.name).ok_or(No::Missing)?;
                format!("{value:.0},{value:.0}")
            }
            _ => return Err(No::Missing),
        });
    }
    if verb != "set" {
        return Err(No::Missing);
    }
    let radio = desk.connected()?;
    match what.as_str() {
        "context" => Ok("OK".into()),
        "frequency-hz" => ok(desk.tune(Vfo::A, real(rest)?)),
        "frequencies-hz" => {
            let (first, second) = rest.split_once([' ', '-']).ok_or(No::Wrong)?;
            desk.tune(Vfo::A, real(first)?)?;
            ok(desk.tune(Vfo::B, real(second)?))
        }
        "button-select" => {
            if let Some((place, value)) = take(rest, &KEYS.map(String::from)) {
                return ok(desk.key(is_on(value)?, place == 1));
            }
            let all = buttons(&radio);
            let names: Vec<String> = all.iter().map(|b| b.0.clone()).collect();
            let (place, value) = take(rest, &names).ok_or(No::Missing)?;
            let (on, control) = (is_on(value)?, all[place].1);
            match control.name.as_str() {
                "split" => ok(desk.split(on)),
                name if on || control.kind == Kind::Switch => ok(desk.set(name, on.into())),
                // An action is let go.
                _ => Ok("OK".into()),
            }
        }
        "dropdown" => {
            let ((name, all, _), after) = dropdown(&radio, rest)?;
            // The name of the choice, and mostly its number behind it.
            let place = match take(after, &all) {
                Some((place, _)) => place,
                None => real(after)? as usize,
            };
            if name == MODE {
                let own = modes(&radio);
                return ok(desk.choose_named(own.get(place).ok_or(No::Wrong)?.1));
            }
            let found = dropdowns(&radio).into_iter().find(|d| d.0 == name);
            ok(desk.set(&found.ok_or(No::Missing)?.1.name, place as f64))
        }
        "slider-pos" => {
            let own = [clean(radio.name())];
            let rest = take(rest, &own).map_or(rest, |t| t.1);
            let all = sliders(&radio);
            let names: Vec<String> = all.iter().map(|s| s.0.clone()).collect();
            let (place, value) = take(rest, &names).ok_or(No::Missing)?;
            ok(desk.set(&all[place].1.name, real(value)?))
        }
        _ => Err(No::Missing),
    }
}

fn is_on(text: &str) -> Done<bool> {
    match text.trim() {
        "1" => Ok(true),
        "0" => Ok(false),
        _ => Err(No::Wrong),
    }
}

/// Name, choices, and which one is chosen.
type Dropdown = (String, Vec<String>, Option<usize>);

/// The one that is named at the beginning, and what comes after the name.
fn dropdown<'a>(radio: &Radio, rest: &'a str) -> Done<(Dropdown, &'a str)> {
    if let Some((_, after)) = take(rest, &[MODE.into()]) {
        let all = modes(radio);
        let now = all.iter().position(|m| m.1 == radio.mode());
        let names = all.into_iter().map(|m| m.0).collect();
        return Ok(((MODE.into(), names, now), after));
    }
    let all = dropdowns(radio);
    let names: Vec<String> = all.iter().map(|d| d.0.clone()).collect();
    let (place, after) = take(rest, &names).ok_or(No::Missing)?;
    let (choices, _) = match &all[place].1.kind {
        Kind::Choice(choices) => (choices, ()),
        _ => return Err(No::Missing),
    };
    let now = radio.value(&all[place].1.name).map(|v| v as usize);
    let choices = choices.iter().map(|c| clean(c)).collect();
    Ok(((names[place].clone(), choices, now), after))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_has_a_header_and_a_zero() {
        let message = wrap("OK");
        assert_eq!(
            message,
            [
                22, 0, 0, 0, 0xCD, 0xAB, 0x34, 0x12, 0x34, 0x12, 0xCD, 0xAB, 0, 0, 0, 0, b'O', 0,
                b'K', 0, 0, 0
            ]
        );
        assert_eq!(unwrap(&message[HEAD..]), "OK");
    }

    #[test]
    fn names_are_found_however_they_are_written() {
        let names = ["TX", "TX Data", "Noise blanker"].map(String::from);
        assert_eq!(take("TX 1", &names), Some((0, " 1")));
        assert_eq!(take("TX~Data 1", &names), Some((1, " 1")));
        assert_eq!(take("{Noise Blanker} 0", &names), Some((2, " 0")));
        assert_eq!(take("noise blanker", &names), Some((2, "")));
        assert_eq!(take("TXY 1", &names), None);
        // Not in the middle of a letter.
        assert_eq!(take("ü", &["T".into()]), None);
    }
}
