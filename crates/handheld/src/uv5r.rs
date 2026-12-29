// SPDX-License-Identifier: MPL-2.0

//! How a UV-5R talks over its cable: 9600 baud. The program asks, the radio only answers.
//!
//! Seven magic bytes begin, the radio agrees with [`YES`]. It says what it is after a 2, and agrees once more. Then
//! `S`, an address and a length read a piece, and `X`, an address, a length and the bytes write one.

use std::ops::Range;
use std::time::Duration;

use crate::channel::Channel;
use crate::family::{Facts, Layout};
use crate::image::ROW;
use crate::job::{Radio, SILENT};
use crate::port::Port;
use crate::settings::{LEVELS, SAVER, SWITCH, VOICE, setting};

/// Channels, settings and names.
pub(crate) const MAIN: Range<usize> = 0..0x1800;
/// The greeting, the version, and what belongs to this one radio: limits of the bands and adjustment of the squelch.
pub(crate) const EXTRA: Range<usize> = 0x1ec0..0x2000;
const NAMES: usize = 0x1000;
const VERSION: Range<usize> = 0x1ef0..0x1efe;

const VOX: &[&str] = &["Off", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10"];
const SHOWN: &[&str] = &["Number", "Name", "Frequency"];

pub(crate) const FACTS: Facts = Facts {
    maker: "Baofeng",
    model: "UV-5R",
    numbers: 0..128,
    letters: 7,
    bands: &[(136_000_000, 174_000_000), (400_000_000, 520_000_000)],
    is_coarse: true,
    has_power: true,
    can_only_listen: true,
    counts_tones: false,
    size: 0x2000,
    read: &[MAIN, EXTRA],
    // Newer radios keep something in the first two that must not change.
    own: &[0x0cf0..0x0d00, 0x0df0..0x0e00, EXTRA],
    // In the order of the menu of the radio.
    settings: &[
        setting("Radio squelch", 0x0e20, LEVELS),
        setting("Battery saver", 0x0e23, SAVER),
        setting("Sends when you speak", 0x0e24, VOX),
        setting("Dual watch", 0x0e27, SWITCH),
        setting("Key beep", 0x0e28, SWITCH),
        setting("Voice of the radio", 0x0e2e, VOICE),
        setting("Upper line shows", 0x0e35, SHOWN),
        setting("Lower line shows", 0x0e36, SHOWN),
        setting("Not on a busy channel", 0x0e37, SWITCH),
        setting("Keys lock by themselves", 0x0e38, SWITCH),
    ],
    baud: 9600,
    piece: 0x40,
};

pub(crate) struct Memory;

impl Layout for Memory {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        let places = [number * ROW, NAMES + number * ROW];
        places.map(|start| start..start + ROW).into()
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        let name = &memory[NAMES + number * ROW..][..ROW];
        Channel::read(&memory[number * ROW..][..ROW], name)
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let (channels, names) = memory.split_at_mut(NAMES);
        let row = &mut channels[number * ROW..][..ROW];
        let name = &mut names[number * ROW..][..ROW];
        match channel {
            Some(channel) => channel.write(row, name),
            None => {
                row.fill(0xff);
                name.fill(0xff);
            }
        }
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        memory[number * ROW..][..4].iter().all(|b| *b == 0xff)
    }
}

/// The version of the program in the radio, as far as it tells.
pub(crate) fn version(memory: &[u8]) -> String {
    let letters = memory[VERSION].iter().filter(|b| (32..127).contains(*b));
    let letters: String = letters.map(|b| char::from(*b)).collect();
    letters.trim().into()
}

const YES: u8 = 6;
/// Of radios since 2012, and of the first ones.
const HELLO: [[u8; 7]; 2] = [
    [0x50, 0xbb, 0xff, 0x20, 0x12, 0x07, 0x25],
    [0x50, 0xbb, 0xff, 0x01, 0x25, 0x98, 0x4d],
];
const TRIES: usize = 3;

const PATIENCE: Duration = Duration::from_millis(1500);
/// The radio needs a moment to keep what it was given.
const REST: Duration = Duration::from_millis(50);

pub(crate) struct Talk;

impl Radio for Talk {
    fn greet(&mut self, port: &mut Port) -> Result<Vec<u8>, String> {
        greet(port).map(Vec::from)
    }

    fn piece(&mut self, port: &mut Port, address: usize, count: usize) -> Result<Vec<u8>, String> {
        let [high, low] = (address as u16).to_be_bytes();
        port.send(&[b'S', high, low, count as u8])?;
        let silent = || format!("The radio went silent at {address:04X}");
        let mut first = port.byte(PATIENCE)?;
        // Some agree with the piece before only now.
        if first == Some(YES) {
            first = port.byte(PATIENCE)?;
        }
        let head = port.bytes(3, PATIENCE)?.ok_or_else(silent)?;
        if first != Some(b'X') || head != [high, low, count as u8] {
            return Err(format!(
                "The radio answered something else at {address:04X}"
            ));
        }
        let piece = port.bytes(count, PATIENCE)?.ok_or_else(silent)?;
        port.send(&[YES])?;
        port.byte(Duration::from_millis(200))?;
        Ok(piece)
    }

    fn write(&mut self, port: &mut Port, address: usize, row: &[u8]) -> Result<(), String> {
        let [high, low] = (address as u16).to_be_bytes();
        let mut message = vec![b'X', high, low, row.len() as u8];
        message.extend(row);
        port.send(&message)?;
        let answer = port.byte(PATIENCE)?;
        port.rest(REST);
        match answer {
            Some(YES) => Ok(()),
            Some(_) => Err(format!(
                "The radio refused what was written at {address:04X}"
            )),
            None => Err(format!("The radio went silent at {address:04X}")),
        }
    }
}

/// Some radios say what they are with twelve bytes instead of eight.
fn short(ident: &[u8]) -> Option<[u8; 8]> {
    if ident.last() != Some(&0xdd) {
        return None;
    }
    match ident {
        [a, _, _, b, _, c, _, rest @ ..] if ident.len() == 12 => {
            [&[*a, *b, *c], rest].concat().try_into().ok()
        }
        _ => ident.try_into().ok(),
    }
}

/// Returns what the radio says it is.
fn greet(port: &mut Port) -> Result<[u8; 8], String> {
    for number in 0..TRIES * HELLO.len() {
        port.clear()?;
        // It misses some if they come at full speed.
        for byte in HELLO[number % HELLO.len()] {
            port.send(&[byte])?;
            port.rest(Duration::from_millis(10));
        }
        if port.byte(PATIENCE)? != Some(YES) {
            port.rest(Duration::from_millis(300));
            continue;
        }
        port.send(&[2])?;
        let mut ident = Vec::new();
        while ident.len() < 12 && ident.last() != Some(&0xdd) {
            match port.byte(PATIENCE)? {
                Some(byte) => ident.push(byte),
                None => break,
            }
        }
        let ident = short(&ident).ok_or(
            "This radio is of a kind that is not known here. Nothing was written".to_string(),
        )?;
        port.send(&[YES])?;
        if port.byte(PATIENCE)? != Some(YES) {
            return Err("The radio does not let its memory be read".into());
        }
        return Ok(ident);
    }
    Err(SILENT.into())
}
